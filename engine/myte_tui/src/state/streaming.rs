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
use myte_dm::session::{self, Awaiting};
use myte_dm::tools::WorkerId;
use myte_dm::usage::TokenUsage;
use tokio_util::sync::CancellationToken;

use crate::session::transcript::WorkerRun;
use crate::session::{Round, RoundStats, Session, Transcript};
use crate::state::EventPipe;

mod status;

pub use status::StreamingStatus;

/// An event from the task that runs a round.
#[expect(
    clippy::large_enum_variant,
    reason = "almost every event is `Stream`, boxing it costs an allocation per event"
)]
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
        let input = session::input_message(&prompt.awaiting, &prompt.reply)?;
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
            StreamEvent::End { output } => self.on_stream_end(output, session),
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
            context: output.context.map(|context| *context),
        };

        // Zero-valued usage means the provider reported nothing: no node stats.
        let stats = RoundStats {
            master: output.usage,
            workers: output.worker_usage,
        };
        let stats = stats.has_values().then_some(stats);
        session.append_round(Round {
            transcript,
            campaign: output.campaign,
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

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use myte_dm::message::{AssistantContent, UserContent};
    use myte_dm::session::{Author, GameMode, RoundEnd, SessionOp};
    use std::collections::HashMap;

    pub(crate) fn output(end: RoundEnd, next: Awaiting) -> PromptOutput {
        PromptOutput {
            new_messages: vec![
                Message::User {
                    content: vec![UserContent::Text {
                        text: "in".to_string(),
                    }],
                },
                Message::Assistant {
                    content: vec![AssistantContent::Text {
                        text: "partial".to_string(),
                    }],
                },
            ],
            worker_messages: HashMap::new(),
            campaign: None,
            command_log: Vec::new(),
            steps: Vec::new(),
            usage: TokenUsage::default(),
            worker_usage: HashMap::new(),
            context: None,
            worker_contexts: HashMap::new(),
            next,
            end,
        }
    }

    fn streaming() -> Streaming {
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let mut streaming = Streaming::new(tx);
        streaming.master = LiveAgent {
            fold: TranscriptFold::new(Message::user_text("in")),
            status: StreamingStatus::Waiting,
            last_event: None,
            context: None,
        };
        streaming
    }

    pub(crate) fn context(persona: &str, text: &str) -> AgentContext {
        use myte_dm::round::RenderedDoc;
        AgentContext {
            persona: persona.to_string(),
            model_id: "model".to_string(),
            preamble: RenderedDoc {
                template: "preamble/test.md".to_string(),
                text: format!("You are {persona}."),
            },
            docs: vec![RenderedDoc {
                template: "docs/test.md".to_string(),
                text: text.to_string(),
            }],
        }
    }

    #[test]
    fn agent_contexts_show_live_and_commit_with_the_round() {
        let mut streaming = streaming();
        let mut session = Session::default();
        let worker = start_worker(&mut streaming, &mut session, None);
        let send = |streaming: &mut Streaming, session: &mut Session, id: Option<&WorkerId>| {
            streaming.on_stream_event(
                StreamEvent::from(HarnessEvent::AgentContext {
                    worker_id: id.cloned(),
                    context: context("live", "live doc"),
                }),
                session,
            );
        };
        send(&mut streaming, &mut session, None);
        send(&mut streaming, &mut session, Some(&worker));
        assert_eq!(streaming.context(None).unwrap().persona, "live");
        assert_eq!(streaming.context(Some(&worker)).unwrap().persona, "live");

        let mut done = output(RoundEnd::Completed { op: None }, Awaiting::Message);
        done.context = Some(Box::new(context("master", "master doc")));
        done.worker_contexts
            .insert(worker.clone(), context("worldsmith", "worker doc"));
        streaming.on_stream_event(StreamEvent::End { output: done }, &mut session);

        assert!(streaming.context(None).is_none());
        let (_, checkpoint) = session.active_checkpoint();
        let round = checkpoint.rounds().last().unwrap();
        assert_eq!(round.transcript.context.as_ref().unwrap().persona, "master");
        let run = &checkpoint.workers()[&worker];
        assert_eq!(run.name, "worldsmith");
        assert_eq!(run.context.as_ref().unwrap().docs[0].text, "worker doc");
    }

    #[test]
    fn a_failed_round_commits_the_engine_output() {
        let mut streaming = streaming();
        let mut session = Session::default();

        let failure = RoundEnd::Failed {
            message: "boom".to_string(),
            cause: myte_dm::session::FailureCause::Transient,
        };
        let next = Awaiting::Message.next(&failure);
        streaming.on_stream_event(
            StreamEvent::End {
                output: output(failure, next),
            },
            &mut session,
        );

        assert!(!streaming.is_streaming());
        assert!(streaming.active_chat(None).is_empty());
        let (_, checkpoint) = session.active_checkpoint();
        let round = checkpoint.rounds().last().unwrap();
        assert!(matches!(round.end, RoundEnd::Failed { .. }));
        assert_eq!(round.transcript.chat.len(), 2);
        assert!(matches!(session.awaiting(), Awaiting::Recover { .. }));
    }

    #[test]
    fn a_worker_run_gets_its_metadata_and_its_engine_transcript() {
        let mut streaming = streaming();
        let mut session = Session::default();
        let worker = WorkerId::new();

        streaming.on_stream_event(
            StreamEvent::from(HarnessEvent::WorkerStart {
                id: worker.clone(),
                parent_id: None,
                name: "scout".to_string(),
                title: "Look".to_string(),
                prompt: "look up".to_string(),
            }),
            &mut session,
        );
        streaming.on_stream_event(
            StreamEvent::worker_prompt(
                PromptEvent::TextDelta {
                    text: "found".to_string(),
                },
                worker.clone(),
            ),
            &mut session,
        );
        assert_eq!(streaming.active_chat(Some(&worker)).len(), 2);

        let mut done = output(RoundEnd::Completed { op: None }, Awaiting::Message);
        done.worker_messages.insert(worker.clone(), vec![]);
        streaming.on_stream_event(StreamEvent::End { output: done }, &mut session);

        let (_, checkpoint) = session.active_checkpoint();
        let run = &checkpoint.workers()[&worker];
        assert_eq!(run.name, "scout");
        assert_eq!(run.prompt, "look up");
        assert!(run.messages.is_empty());
    }

    #[test]
    fn the_round_in_flight_shows_its_commands_and_live_workers() {
        let mut streaming = streaming();
        let mut session = Session::default();
        let worker = start_worker(&mut streaming, &mut session, None);
        let record = CommandRecord {
            worker_id: Some(worker.clone()),
            cmd_id: "c1".to_string(),
            name: "inspect".to_string(),
            icon: String::new(),
            summary: "Inspect".to_string(),
            success: true,
            mutated: false,
            message: String::new(),
        };
        streaming.on_stream_event(
            StreamEvent::from(HarnessEvent::Command { record }),
            &mut session,
        );

        assert_eq!(streaming.commands().len(), 1);
        let live = streaming.workers().collect::<Vec<_>>();
        assert_eq!(live.len(), 1);
        assert_eq!(live[0].id, &worker);
        assert_eq!(live[0].run.name, "worldsmith");
        assert_eq!(streaming.active_chat(Some(&worker)).len(), 1);
        assert!(!live[0].ended);

        let done = output(RoundEnd::Completed { op: None }, Awaiting::Message);
        streaming.on_stream_event(StreamEvent::End { output: done }, &mut session);
        assert!(streaming.commands().is_empty());
        assert_eq!(streaming.workers().count(), 0);
    }

    fn start_worker(
        streaming: &mut Streaming,
        session: &mut Session,
        parent: Option<&WorkerId>,
    ) -> WorkerId {
        let id = WorkerId::new();
        streaming.on_stream_event(
            StreamEvent::from(HarnessEvent::WorkerStart {
                id: id.clone(),
                parent_id: parent.cloned(),
                name: "worldsmith".to_string(),
                title: "Build".to_string(),
                prompt: "build".to_string(),
            }),
            session,
        );
        id
    }

    fn end_worker(streaming: &mut Streaming, session: &mut Session, id: &WorkerId) {
        streaming.on_stream_event(
            StreamEvent::from(HarnessEvent::WorkerEnd { id: id.clone() }),
            session,
        );
    }

    #[test]
    fn an_agent_pauses_while_a_worker_below_it_streams() {
        let mut streaming = streaming();
        let mut session = Session::default();
        let outer = start_worker(&mut streaming, &mut session, None);
        let inner = start_worker(&mut streaming, &mut session, Some(&outer));

        assert!(matches!(
            streaming.status_for(None),
            StreamingStatus::Paused
        ));
        assert!(matches!(
            streaming.status_for(Some(&outer)),
            StreamingStatus::Paused
        ));
        assert!(matches!(
            streaming.status_for(Some(&inner)),
            StreamingStatus::Working
        ));
        assert_eq!(streaming.running_workers(), 2);

        end_worker(&mut streaming, &mut session, &inner);
        assert!(matches!(
            streaming.status_for(Some(&outer)),
            StreamingStatus::Working
        ));
        assert!(matches!(
            streaming.status_for(Some(&inner)),
            StreamingStatus::Done
        ));
        assert!(matches!(
            streaming.status_for(None),
            StreamingStatus::Paused
        ));

        end_worker(&mut streaming, &mut session, &outer);
        assert!(matches!(
            streaming.status_for(None),
            StreamingStatus::Waiting
        ));
        assert_eq!(streaming.running_workers(), 0);
    }

    #[test]
    fn a_failed_worker_stays_failed_after_its_end() {
        let mut streaming = streaming();
        let mut session = Session::default();
        let worker = start_worker(&mut streaming, &mut session, None);
        streaming.on_stream_event(
            StreamEvent::worker_prompt(
                PromptEvent::Error {
                    message: "boom".to_string(),
                    cause: myte_dm::session::FailureCause::Transient,
                },
                worker.clone(),
            ),
            &mut session,
        );
        end_worker(&mut streaming, &mut session, &worker);
        assert!(matches!(
            streaming.status_for(Some(&worker)),
            StreamingStatus::Failed
        ));
    }

    #[test]
    fn usage_sums_over_master_and_workers() {
        let mut streaming = streaming();
        let mut session = Session::default();
        let usage = |input_tokens| PromptEvent::Usage {
            usage: TokenUsage {
                input_tokens,
                ..Default::default()
            },
        };

        streaming.on_stream_event(StreamEvent::master_prompt(usage(100)), &mut session);
        streaming.on_stream_event(
            StreamEvent::worker_prompt(usage(50), WorkerId::new()),
            &mut session,
        );
        assert_eq!(streaming.round_usage().input_tokens, 150);
    }

    #[test]
    fn a_checkpoint_op_locks_the_parent_and_kicks_off_the_child() {
        let mut streaming = streaming();
        let mut session = Session::default();
        let root = session.cursor.clone();
        let op = SessionOp::Checkpoint {
            stamp: "At the gate".to_string(),
            message: Some("Open with the guards.".to_string()),
            author: "Lore Master".to_string(),
            game_mode: Some(GameMode::Play),
            allow_custom_message: true,
        };
        let end = RoundEnd::Completed { op: Some(op) };
        let next = Awaiting::Message.next(&end);

        streaming.on_stream_event(
            StreamEvent::End {
                output: output(end, next),
            },
            &mut session,
        );

        let root_cp = &session.tree[&root];
        assert_eq!(root_cp.rounds().count(), 1);
        assert_eq!(root_cp.stamp(), Some("At the gate"));
        assert!(matches!(root_cp.awaiting(), Awaiting::Nothing));
        let (_, child) = session.active_checkpoint();
        assert_eq!(child.parent.as_ref(), Some(&root));
        assert!(matches!(child.mode, GameMode::Play));
        assert!(child.nodes().is_empty());
        assert!(matches!(
            session.awaiting(),
            Awaiting::Kickoff { context, message, author, allow_custom_message: true }
                if context == "partial"
                    && message.as_deref() == Some("Open with the guards.")
                    && *author == Author::Persona { name: "Lore Master".to_string() }
        ));
    }

    #[test]
    fn a_choices_op_stays_on_the_same_checkpoint() {
        let mut streaming = streaming();
        let mut session = Session::default();
        let cursor = session.cursor.clone();
        let op = || SessionOp::Choices {
            choices: vec!["A".to_string(), "B".to_string()],
            multiple_choice: true,
            allow_text_input: false,
        };
        let end = RoundEnd::Completed { op: Some(op()) };
        let next = Awaiting::Message.next(&end);

        streaming.on_stream_event(
            StreamEvent::End {
                output: output(end, next),
            },
            &mut session,
        );

        assert_eq!(session.cursor, cursor);
        assert_eq!(session.tree.len(), 1);
        assert!(matches!(
            session.awaiting(),
            Awaiting::Choice {
                multiple_choice: true,
                allow_text_input: false,
                ..
            }
        ));
    }

    #[test]
    fn only_the_round_in_flight_is_current() {
        let mut streaming = streaming();
        streaming.generation = 2;
        assert!(!streaming.is_current(1));
        assert!(streaming.is_current(2));

        streaming.master.status = StreamingStatus::Ready;
        assert!(!streaming.is_current(2));
    }
}
