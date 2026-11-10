use std::any::Any;
use std::panic::AssertUnwindSafe;
use std::sync::Arc;
use std::time::Instant;

use futures::{FutureExt, StreamExt};
use indexmap::IndexMap;
use myte_dm::event::{HarnessEvent, PromptEvent, StreamEvent};
use myte_dm::fold::TranscriptFold;
use myte_dm::harness::{Harness, HarnessResult, Interrupt, InterruptHandle};
use myte_dm::message::Message;
use myte_dm::prompt::{PromptInput, PromptOutput};
use myte_dm::round::{AgentContext, CommandRecord, RoundStep};
use myte_dm::session;
use myte_dm::tools::WorkerId;
use myte_dm::usage::TokenUsage;
use tokio_util::sync::CancellationToken;

use crate::session::transcript::WorkerRun;
use crate::session::{Round, RoundStats, Session, Transcript};
use crate::state::EventPipe;

mod status;

pub use status::StreamingStatus;

/// An event from the task that runs a round.
pub enum RoundEvent {
    /// An event of the engine stream.
    Stream(StreamEvent),
    /// The round stopped before the engine could end it: the engine did not
    /// start it, the task panicked, or the stream ended with no `End`.
    /// Nothing commits.
    Abort { message: String },
}

/// Round event tagged with the generation of the round that produced it.
/// An event from a cancelled or superseded round is dropped on arrival.
pub struct TaggedRoundEvent {
    pub generation: u64,
    pub event: RoundEvent,
}

pub struct Streaming {
    pub pipe: EventPipe,
    pub started_at: Instant,
    master: LiveAgent,
    /// Workers of the round in flight, in start order.
    workers: IndexMap<WorkerId, LiveWorker>,
    /// Commands of the round in flight, in arrival order. For display only:
    /// the committed log comes from [`PromptOutput`].
    commands: Vec<CommandRecord>,
    /// Steps of the round in flight, in arrival order. The harness sends them in the order
    /// of its ledger, so the committed steps match. For display only.
    steps: Vec<RoundStep>,
    pub cancel_token: CancellationToken,
    /// Identifies the round in flight. Events tagged with an older
    /// generation belong to a dead round and are dropped on arrival.
    pub generation: u64,
    /// The chat input text from just before the round in flight started.
    /// The committed round keeps it as [`Round::input`] for undo.
    /// A cancel puts it back into the input field, as an undo of the committed round would.
    pub input_before: String,
    /// Interrupts the round in flight. An interrupt takes it, so a second interrupt does nothing.
    pub interrupt: Option<InterruptHandle>,
    /// Increases on each change to the live messages. Views compare it to skip unchanged frames.
    /// Every method that changes `master` or `workers` must increase it: a missed change
    /// leaves stale lines in the chat until the next event.
    revision: u64,
}

/// One agent of the round in flight.
#[derive(Default)]
struct LiveAgent {
    /// For display only: the committed node comes from [`PromptOutput`].
    fold: TranscriptFold,
    status: StreamingStatus,
    last_event: Option<Instant>,
    /// From `AgentContext`. For display only: the committed node gets it from [`PromptOutput`].
    context: Option<AgentContext>,
}

impl LiveAgent {
    fn feed(&mut self, event: &PromptEvent) {
        if let Some(status) = status::status_from_event(event) {
            self.status = status;
        }
        self.last_event = Some(Instant::now());
        self.fold.feed(event);
    }
}

struct LiveWorker {
    /// Metadata from `WorkerStart`. The messages stay empty: the fold holds the
    /// live messages, the output the committed ones.
    run: WorkerRun,
    agent: LiveAgent,
    /// Set by `WorkerEnd`.
    ended: bool,
}

impl LiveWorker {
    fn new(fold: TranscriptFold) -> Self {
        Self {
            run: WorkerRun::default(),
            agent: LiveAgent {
                fold,
                status: StreamingStatus::Waiting,
                last_event: None,
                context: None,
            },
            ended: false,
        }
    }
}

/// Read-only view of one worker of the round in flight.
pub struct LiveWorkerView<'a> {
    pub id: &'a WorkerId,
    /// Metadata from `WorkerStart`. Its `messages` stay empty: see [`Streaming::active_chat`].
    pub run: &'a WorkerRun,
    /// Set by `WorkerEnd`.
    pub ended: bool,
}

impl Streaming {
    pub fn new(pipe: EventPipe) -> Self {
        Self {
            pipe,
            started_at: Instant::now(),
            master: LiveAgent::default(),
            workers: IndexMap::new(),
            commands: Vec::new(),
            steps: Vec::new(),
            cancel_token: CancellationToken::new(),
            generation: 0,
            input_before: String::new(),
            interrupt: None,
            revision: 0,
        }
    }

    /// See [`Streaming::revision`]. A different value can mean different live messages.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn active_chat(&self, worker_id: Option<&WorkerId>) -> &[Message] {
        self.agent(worker_id)
            .map_or(&[], |agent| agent.fold.messages())
    }

    /// Workers of the round in flight, in start order.
    pub fn workers(&self) -> impl Iterator<Item = LiveWorkerView<'_>> {
        self.workers.iter().map(|(id, worker)| LiveWorkerView {
            id,
            run: &worker.run,
            ended: worker.ended,
        })
    }

    /// The rendered context of an agent of the round in flight. `None` marks the master agent.
    pub fn context(&self, worker_id: Option<&WorkerId>) -> Option<&AgentContext> {
        self.agent(worker_id)?.context.as_ref()
    }

    /// Commands of the round in flight, in arrival order.
    pub fn commands(&self) -> &[CommandRecord] {
        &self.commands
    }

    /// Steps of the round in flight, in arrival order.
    pub fn steps(&self) -> &[RoundStep] {
        &self.steps
    }

    /// Aggregate token usage folded so far, across master and workers.
    pub fn round_usage(&self) -> TokenUsage {
        self.workers
            .values()
            .map(|worker| worker.agent.fold.usage())
            .fold(self.master.fold.usage(), |acc, usage| acc + usage)
    }

    /// Workers of the round in flight that still stream.
    pub fn running_workers(&self) -> usize {
        self.workers
            .values()
            .filter(|worker| worker.agent.status.is_running())
            .count()
    }

    /// Reset streaming state, cancelling any currently active stream.
    pub fn reset(&mut self) {
        self.started_at = Instant::now();
        self.master = LiveAgent::default();
        self.workers.clear();
        self.commands.clear();
        self.steps.clear();
        self.cancel_token.cancel();
        self.cancel_token = CancellationToken::new();
        self.interrupt = None;
        self.revision += 1;
    }

    pub fn is_streaming(&self) -> bool {
        !matches!(self.master.status, StreamingStatus::Ready)
    }

    /// `true` if an event of `generation` belongs to the round in flight.
    pub fn is_current(&self, generation: u64) -> bool {
        generation == self.generation && self.is_streaming()
    }

    fn agent(&self, worker_id: Option<&WorkerId>) -> Option<&LiveAgent> {
        match worker_id {
            None => Some(&self.master),
            Some(id) => self.workers.get(id).map(|worker| &worker.agent),
        }
    }

    /// `true` while a worker that `me` spawned, directly or through other workers, streams.
    fn is_delegated(&self, me: Option<&WorkerId>) -> bool {
        self.workers
            .iter()
            .filter(|(_, worker)| !worker.ended)
            .any(|(id, _)| self.descends_from(id, me))
    }

    fn descends_from(&self, id: &WorkerId, ancestor: Option<&WorkerId>) -> bool {
        let mut parent = self.workers.get(id).and_then(|w| w.run.parent.as_ref());
        loop {
            if parent == ancestor {
                return true;
            }
            match parent {
                None => return false,
                Some(id) => parent = self.workers.get(id).and_then(|w| w.run.parent.as_ref()),
            }
        }
    }

    /// Start a round. Fails before any state changes when the `Awaiting` of
    /// the prompt does not accept its `Reply`.
    pub fn begin_streaming(
        &mut self,
        prompt: PromptInput,
        input_before: String,
        harness: Arc<Harness>,
    ) -> HarnessResult<()> {
        let input = session::input_message(
            &prompt.awaiting,
            &prompt.reply,
            &prompt.mode,
            prompt.table.as_ref(),
        )?;
        let result_sender = self.pipe.clone();

        self.reset();
        self.generation += 1;
        let generation = self.generation;
        self.input_before = input_before;
        self.master = LiveAgent {
            fold: TranscriptFold::new(input),
            status: StreamingStatus::Waiting,
            last_event: None,
            context: None,
        };
        self.revision += 1;
        let interrupt = Interrupt::new();
        self.interrupt = Some(interrupt.handle());

        // Streaming runs as a detached async task and reports back to the app via a channel.
        // Any way the task stops without an engine `End` becomes an Abort.
        let cancel = self.cancel_token.clone();
        tokio::spawn(async move {
            let send = |event: RoundEvent| {
                result_sender
                    .send(TaggedRoundEvent { generation, event })
                    .ok();
            };
            let round = async {
                let mut stream = match harness.stream_prompt(prompt, interrupt).await {
                    Ok(stream) => stream,
                    Err(error) => {
                        send(RoundEvent::Abort {
                            message: error.to_string(),
                        });
                        return;
                    }
                };
                let mut ended = false;
                loop {
                    tokio::select! {
                        biased;
                        _ = cancel.cancelled() => return,
                        event = stream.next() => match event {
                            Some(event) => {
                                ended |= matches!(event, StreamEvent::End { .. });
                                send(RoundEvent::Stream(event));
                            }
                            None => break,
                        }
                    }
                }
                if !ended {
                    send(RoundEvent::Abort {
                        message: "the engine stream ended with no end event".to_string(),
                    });
                }
            };
            if let Err(panic) = AssertUnwindSafe(round).catch_unwind().await {
                send(RoundEvent::Abort {
                    message: format!("the round panicked: {}", panic_message(panic.as_ref())),
                });
            }
        });
        Ok(())
    }

    /// Fold an engine event into the round in flight. The caller checks the
    /// generation first, see [`Streaming::is_current`].
    pub fn on_stream_event(&mut self, event: StreamEvent, session: &mut Session) {
        self.revision += 1;
        match event {
            StreamEvent::Prompt { ev, worker_id } => {
                let agent = match worker_id {
                    None => &mut self.master,
                    Some(id) => {
                        &mut self
                            .workers
                            .entry(id)
                            .or_insert_with(|| LiveWorker::new(TranscriptFold::default()))
                            .agent
                    }
                };
                agent.feed(&ev);
            }
            StreamEvent::Harness { ev } => match ev {
                HarnessEvent::WorkerStart {
                    id,
                    parent_id,
                    name,
                    title,
                    prompt,
                } => {
                    let fold = TranscriptFold::new(Message::user_text(&prompt));
                    let worker = self
                        .workers
                        .entry(id.clone())
                        .or_insert_with(|| LiveWorker::new(fold));
                    worker.run = WorkerRun {
                        name,
                        title,
                        prompt,
                        parent: parent_id,
                        messages: Vec::new(),
                        context: None,
                    };
                    worker.agent.status = StreamingStatus::Working;
                    worker.agent.last_event = Some(Instant::now());
                    self.steps.push(RoundStep::WorkerStart { worker_id: id });
                }
                HarnessEvent::WorkerEnd { id } => {
                    // A worker that failed keeps Failed: it must not read as finished.
                    if let Some(worker) = self.workers.get_mut(&id) {
                        worker.ended = true;
                        if worker.agent.status.is_running() {
                            worker.agent.status = StreamingStatus::Done;
                        }
                    }
                    self.steps.push(RoundStep::WorkerEnd { worker_id: id });
                }
                HarnessEvent::Command { record } => {
                    self.steps.push(RoundStep::Command {
                        cmd_id: record.cmd_id.clone(),
                    });
                    self.commands.push(record);
                }
                HarnessEvent::AgentContext { worker_id, context } => {
                    let agent = match worker_id {
                        None => &mut self.master,
                        Some(id) => {
                            &mut self
                                .workers
                                .entry(id)
                                .or_insert_with(|| LiveWorker::new(TranscriptFold::default()))
                                .agent
                        }
                    };
                    agent.context = Some(context);
                }
            },
            StreamEvent::End { output } => self.on_stream_end(*output, session),
        }
    }

    /// Commit the round as one node. [`PromptOutput`] is authoritative for
    /// the transcript, also for a failed round. The client adds only the
    /// worker metadata from `WorkerStart`. After the node lands, the session
    /// op of a completed round applies, for example a checkpoint op that locks
    /// the checkpoint and opens a child.
    fn on_stream_end(&mut self, output: PromptOutput, session: &mut Session) {
        self.master = LiveAgent::default();
        self.commands.clear();
        self.steps.clear();
        let mut workers: IndexMap<WorkerId, WorkerRun> = std::mem::take(&mut self.workers)
            .into_iter()
            .map(|(id, worker)| (id, worker.run))
            .collect();

        let session_op = output.session_op().cloned();
        for (id, messages) in output.worker_messages {
            workers.entry(id).or_default().messages = messages;
        }
        for (id, context) in output.worker_contexts {
            workers.entry(id).or_default().context = Some(context);
        }
        let transcript = Transcript {
            chat: output.new_messages,
            workers,
            commands: output.command_log,
            steps: output.steps,
            context: output.context,
        };

        // Zero-valued usage means the provider reported nothing: no node stats.
        let stats = RoundStats {
            master: output.usage,
            workers: output.worker_usage,
        };
        let stats = stats.has_values().then_some(stats);
        session.append_round(Round {
            transcript,
            campaign: output.campaign.map(Box::new),
            stats,
            end: output.end,
            next: output.next,
            input: std::mem::take(&mut self.input_before),
        });
        if let Some(op) = session_op {
            session.apply_session_op(&op);
        }
    }
}

/// Extract a readable message from a caught panic payload.
fn panic_message(payload: &(dyn Any + Send)) -> String {
    payload
        .downcast_ref::<&str>()
        .map(|s| s.to_string())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "unknown panic payload".to_string())
}
