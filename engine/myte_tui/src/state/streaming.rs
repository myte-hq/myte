use std::any::Any;
use std::collections::HashMap;
use std::panic::AssertUnwindSafe;
use std::sync::Arc;
use std::time::Instant;

use futures::{FutureExt, StreamExt};
use indexmap::IndexMap;
use myte_dm::event::{HarnessEvent, StreamEvent};
use myte_dm::fold::TranscriptFold;
use myte_dm::harness::{Harness, HarnessResult, Interrupt, InterruptHandle};
use myte_dm::message::Message;
use myte_dm::prompt::{PromptInput, PromptOutput};
use myte_dm::session::{self, Reply, RoundEnd};
use myte_dm::tools::WorkerId;
use myte_dm::usage::TokenUsage;
use tokio_util::sync::CancellationToken;

use crate::session::transcript::WorkerRun;
use crate::session::{Author, RoundStats, Session, Transcript};
use crate::state::EventPipe;

mod status;

// TODO: Motherlode of slop related to stream cancels, interruptions and failure handling in general. Needs careful review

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
    /// Generation of the round this event belongs to.
    pub generation: u64,
    /// The event itself.
    pub event: RoundEvent,
}

pub struct Streaming {
    pub pipe: EventPipe,
    pub started_at: Instant,
    /// Live folds per agent, master keyed `None`. For display only: the
    /// committed node comes from [`PromptOutput`].
    pub folds: HashMap<Option<WorkerId>, TranscriptFold>,
    /// Workers of the round in flight, in start order. Their messages stay
    /// empty: the folds hold the live messages, the output the committed ones.
    pub workers: IndexMap<WorkerId, WorkerRun>,
    pub status: StreamingStatus,
    pub last_event: Instant,
    pub worker_streams: HashMap<WorkerId, WorkerStream>,
    pub live_workers: HashMap<WorkerId, Option<WorkerId>>,
    pub cancel_token: CancellationToken,
    /// Identifies the round in flight. Events tagged with an older
    /// generation belong to a dead round and are dropped on arrival.
    pub generation: u64,
    /// Input text of the round in flight. True cancel forgets the round but
    /// restores the prompt to the input field for editing and resubmitting.
    pub last_input: Option<String>,
    /// Interrupts the round in flight. An interrupt takes it, so a second interrupt does nothing.
    pub interrupt: Option<InterruptHandle>,
}

impl Streaming {
    pub fn new(pipe: EventPipe) -> Self {
        Self {
            pipe,
            started_at: Instant::now(),
            folds: HashMap::new(),
            workers: IndexMap::new(),
            status: StreamingStatus::default(),
            last_event: Instant::now(),
            worker_streams: HashMap::new(),
            live_workers: HashMap::new(),
            cancel_token: CancellationToken::new(),
            generation: 0,
            last_input: None,
            interrupt: None,
        }
    }

    pub fn active_chat(&self, worker_id: Option<&WorkerId>) -> &[Message] {
        self.folds
            .get(&worker_id.cloned())
            .map_or(&[], TranscriptFold::messages)
    }

    /// Aggregate token usage folded so far, across master and workers.
    pub fn round_usage(&self) -> TokenUsage {
        self.folds
            .values()
            .map(TranscriptFold::usage)
            .fold(TokenUsage::default(), |acc, usage| acc + usage)
    }

    /// Reset streaming state, cancelling any currently active stream.
    pub fn reset(&mut self) {
        self.started_at = Instant::now();
        self.folds.clear();
        self.workers.clear();
        self.status = StreamingStatus::Ready;
        self.last_event = Instant::now();
        self.worker_streams.clear();
        self.live_workers.clear();
        self.cancel_token.cancel();
        self.cancel_token = CancellationToken::new();
        self.interrupt = None;
    }

    pub fn is_streaming(&self) -> bool {
        !matches!(self.status, StreamingStatus::Ready)
    }

    /// `true` if an event of `generation` belongs to the round in flight.
    pub fn is_current(&self, generation: u64) -> bool {
        generation == self.generation && self.is_streaming()
    }

    fn is_delegated(&self, me: Option<&WorkerId>) -> bool {
        match me {
            None => !self.live_workers.is_empty(),
            Some(me) => self
                .live_workers
                .keys()
                .any(|w| self.has_live_ancestor(w, me)),
        }
    }

    fn has_live_ancestor(&self, w: &WorkerId, anc: &WorkerId) -> bool {
        let mut cur = self.live_workers.get(w);
        while let Some(parent) = cur.and_then(Option::as_ref) {
            if parent == anc {
                return true;
            }
            cur = self.live_workers.get(parent);
        }
        false
    }

    fn last_activity(&self, agent: Option<&WorkerId>) -> Instant {
        agent
            .and_then(|id| self.worker_streams.get(id))
            .map(|w| w.last_event)
            .unwrap_or(self.last_event)
    }

    /// Start a round. Fails before any state changes when the `Awaiting` of
    /// the prompt does not accept its `Reply`.
    pub fn begin_streaming(
        &mut self,
        prompt: PromptInput,
        harness: Arc<Harness>,
    ) -> HarnessResult<()> {
        let input = session::input_message(&prompt.awaiting, &prompt.reply, &prompt.history)?;
        let result_sender = self.pipe.clone();

        self.reset();
        self.generation += 1;
        let generation = self.generation;
        self.last_input = match &prompt.reply {
            Reply::Message { text } => Some(text.clone()),
            _ => None,
        };
        self.folds.insert(None, TranscriptFold::new(input));
        self.status = StreamingStatus::Waiting;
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
        match event {
            StreamEvent::Prompt { ev, worker_id } => {
                if let Some(id) = &worker_id {
                    let status = status::status_from_event(&ev);
                    let stream = self
                        .worker_streams
                        .entry(id.clone())
                        .or_insert(WorkerStream {
                            last_event: Instant::now(),
                            status: StreamingStatus::Waiting,
                        });
                    if let Some(status) = status {
                        stream.status = status;
                    }
                    stream.last_event = Instant::now();
                } else if let Some(status) = status::status_from_event(&ev) {
                    self.status = status;
                }
                self.folds.entry(worker_id).or_default().feed(&ev);
            }
            StreamEvent::Harness { ev } => match ev {
                HarnessEvent::WorkerStart {
                    id,
                    parent_id,
                    name,
                    title,
                    prompt,
                } => {
                    // Feed the delegation tree. The parent's Paused
                    // state is derived from live_workers in
                    // status_for, never written directly.
                    self.live_workers.insert(id.clone(), parent_id.clone());
                    self.worker_streams.insert(
                        id.clone(),
                        WorkerStream {
                            status: StreamingStatus::Working,
                            last_event: Instant::now(),
                        },
                    );
                    self.folds
                        .entry(Some(id.clone()))
                        .or_insert_with(|| TranscriptFold::new(Message::user_text(&prompt)));
                    self.workers.insert(
                        id,
                        WorkerRun {
                            name,
                            title,
                            prompt,
                            parent: parent_id,
                            messages: Vec::new(),
                        },
                    );
                }
                HarnessEvent::WorkerEnd { id } => {
                    self.live_workers.remove(&id);
                    // Keep the entry: "done" must outlive the worker.
                    // A Failed status must outlive it too; a worker that
                    // died mid-stream must not read as finished.
                    if let Some(w) = self.worker_streams.get_mut(&id)
                        && w.status.is_running()
                    {
                        w.status = StreamingStatus::Done;
                    }
                }
                HarnessEvent::Command { .. } => {}
            },
            StreamEvent::End { output } => self.on_stream_end(output, session),
        }
        self.last_event = Instant::now();
    }

    /// Commit the round as one node. [`PromptOutput`] is authoritative for
    /// the transcript, also for a failed round. The client adds only the
    /// worker metadata from `WorkerStart`. After the node lands, the session
    /// op of a completed round applies, for example spawning a stamped child
    /// checkpoint.
    fn on_stream_end(&mut self, output: PromptOutput, session: &mut Session) {
        // Worker entries persist: WorkerEnd has already marked them Done
        // and the status line needs them after the stream ends.
        self.status = StreamingStatus::Ready;
        self.folds.clear();

        let session_op = output.session_op().cloned();
        let author = match output.end {
            RoundEnd::Failed { .. } => Author::Engine,
            _ => Author::AgentRound,
        };
        let mut workers = std::mem::take(&mut self.workers);
        for (id, messages) in output.worker_messages {
            workers.entry(id).or_default().messages = messages;
        }
        let transcript = Transcript {
            chat: output.new_messages,
            workers,
            commands: output.command_log,
        };

        // Zero-valued usage means the provider reported nothing: no node stats.
        let stats = RoundStats {
            master: output.usage,
            workers: output.worker_usage,
        };
        let stats = stats.has_values().then_some(stats);
        session.append_node(
            author,
            transcript,
            output.campaign,
            stats,
            Some((output.end, output.next)),
        );
        if let Some(op) = session_op {
            session.apply_session_op(&op);
        }
    }
}

pub struct WorkerStream {
    pub status: StreamingStatus,
    pub last_event: Instant,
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
    use myte_dm::event::PromptEvent;
    use myte_dm::message::{AssistantContent, UserContent};
    use myte_dm::session::{Awaiting, GameMode, SessionOp};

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
            usage: TokenUsage::default(),
            worker_usage: HashMap::new(),
            next,
            end,
        }
    }

    fn streaming() -> Streaming {
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let mut streaming = Streaming::new(tx);
        streaming.status = StreamingStatus::Waiting;
        streaming
            .folds
            .insert(None, TranscriptFold::new(Message::user_text("in")));
        streaming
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
        let node = checkpoint.nodes.last().unwrap();
        assert!(matches!(node.author, Author::Engine));
        assert_eq!(node.transcript.as_ref().unwrap().chat.len(), 2);
        assert!(matches!(session.awaiting(), Awaiting::Recover { .. }));
    }

    #[test]
    fn a_worker_run_gets_its_metadata_and_its_engine_transcript() {
        let mut streaming = streaming();
        let mut session = Session::default();
        let worker = WorkerId::new();

        streaming.on_stream_event(
            StreamEvent::harness(HarnessEvent::WorkerStart {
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
    fn a_checkpoint_op_spawns_the_stamped_child() {
        let mut streaming = streaming();
        let mut session = Session::default();
        let root = session.cursor.clone();
        let op = |stamp: &str| SessionOp::Checkpoint {
            stamp: stamp.to_string(),
            game_mode: Some(GameMode::Play),
        };
        let end = RoundEnd::Completed {
            op: Some(op("The party reaches the gate.")),
        };
        let next = Awaiting::Message.next(&end);

        streaming.on_stream_event(
            StreamEvent::End {
                output: output(end, next),
            },
            &mut session,
        );

        let root_cp = &session.tree[&root];
        assert_eq!(root_cp.nodes.len(), 1);
        assert_eq!(
            root_cp.stamp.as_deref(),
            Some("The party reaches the gate.")
        );
        let (_, child) = session.active_checkpoint();
        assert_eq!(child.parent.as_ref(), Some(&root));
        assert!(matches!(child.mode, GameMode::Play));
        assert!(child.nodes.is_empty());
        assert!(matches!(
            session.awaiting(),
            Awaiting::Kickoff { stamp } if stamp == "The party reaches the gate."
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

        streaming.status = StreamingStatus::Ready;
        assert!(!streaming.is_current(2));
    }
}
