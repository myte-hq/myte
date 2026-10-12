use std::any::Any;
use std::collections::{HashMap, HashSet};
use std::panic::AssertUnwindSafe;
use std::sync::Arc;
use std::time::Instant;

use futures::{FutureExt, StreamExt};
use myte_dm::event::{HarnessEvent, StreamEvent};
use myte_dm::harness::{Harness, HarnessResult};

use myte_dm::event::PromptEvent;
use myte_dm::message::{
    AssistantContent, Message, Reasoning, ToolCall, ToolFunction, ToolResult, ToolResultContent,
    UserContent,
};
use myte_dm::prompt::{PromptInput, PromptOutput};
use myte_dm::session::{self, Awaiting, Reply, RoundEnd};
use myte_dm::tools::WorkerId;
use myte_dm::usage::TokenUsage;
use tokio_util::sync::CancellationToken;

use crate::session::{Author, RoundStats, Session, Transcript};
use crate::state::EventPipe;

mod status;

// TODO: Motherlode of slop related to stream cancels, interruptions and failure handling in general. Needs careful review

pub use status::StreamingStatus;

/// Failure-marker prefix written into committed transcripts.
/// The chat renderer tints it bold yellow; the harness reads it
/// back as plain text.
pub const FAILURE_MARKER: &str = "[!] ";

/// Recovery rounds the client starts on its own, in a row, before it stops
/// and waits for the user.
pub const MAX_RECOVERIES: u32 = 3;

/// Harness event tagged with the generation of the round that produced it.
/// An event from a cancelled or superseded round is dropped on arrival.
pub struct TaggedStreamEvent {
    /// Generation of the round this event belongs to.
    pub generation: u64,
    /// The harness event itself.
    pub event: StreamEvent,
}

pub struct Streaming {
    pub pipe: EventPipe,
    pub started_at: Instant,
    pub transcript: Transcript,
    pub status: StreamingStatus,
    pub last_event: Instant,
    pub worker_streams: HashMap<WorkerId, WorkerStream>,
    pub live_workers: HashMap<WorkerId, Option<WorkerId>>,
    pub pending_tool_calls: HashMap<String, PendingToolCall>,
    pub cancel_token: CancellationToken,
    /// Identifies the round in flight. Events tagged with an older
    /// generation belong to a dead round and are dropped on arrival.
    pub generation: u64,
    /// Input text of the round in flight. True cancel forgets the round but
    /// restores the prompt to the input field for editing and resubmitting.
    pub last_input: Option<String>,
    /// Folded token usage per agent, master keyed `None`. Feeds the live
    /// tick; on success the committed stats come from [`PromptOutput`] instead.
    pub usage_by_agent: HashMap<Option<WorkerId>, TokenUsage>,
    /// The `Awaiting` that the round in flight answers.
    pub awaiting: Awaiting,
    /// Recovery rounds started in a row without the user. A round that does
    /// not end in `Awaiting::Recover` sets it back to zero. [`Streaming::reset`]
    /// keeps it, since each recovery round starts with a reset.
    pub recoveries: u32,
}

impl Streaming {
    pub fn new(pipe: EventPipe) -> Self {
        Self {
            pipe,
            started_at: Instant::now(),
            transcript: Transcript::new(),
            status: StreamingStatus::default(),
            last_event: Instant::now(),
            worker_streams: HashMap::new(),
            live_workers: HashMap::new(),
            pending_tool_calls: HashMap::new(),
            cancel_token: CancellationToken::new(),
            generation: 0,
            last_input: None,
            usage_by_agent: HashMap::new(),
            awaiting: Awaiting::Message,
            recoveries: 0,
        }
    }

    pub fn active_chat(&self, worker_id: Option<&WorkerId>) -> &[Message] {
        self.transcript.messages_of(worker_id).map_or(&[], |v| v)
    }

    /// Aggregate token usage folded so far, across master and workers.
    pub fn round_usage(&self) -> TokenUsage {
        self.usage_by_agent
            .values()
            .copied()
            .fold(TokenUsage::default(), |acc, usage| acc + usage)
    }

    /// Reset streaming state, cancelling any currently active stream.
    pub fn reset(&mut self) {
        self.started_at = Instant::now();
        self.transcript.clear();
        self.status = StreamingStatus::Ready;
        self.last_event = Instant::now();
        self.worker_streams.clear();
        self.live_workers.clear();
        self.pending_tool_calls.clear();
        self.usage_by_agent.clear();
        self.cancel_token.cancel();
        self.cancel_token = CancellationToken::new();
    }

    pub fn is_streaming(&self) -> bool {
        !matches!(
            self.status,
            StreamingStatus::Ready | StreamingStatus::Error(..)
        )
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
        let input_text = session::input_text(&prompt.awaiting, &prompt.reply, &prompt.history)?;
        let result_sender = self.pipe.clone();

        self.reset();
        self.generation += 1;
        let generation = self.generation;
        self.last_input = match &prompt.reply {
            Reply::Message { text } => Some(text.clone()),
            _ => None,
        };
        self.awaiting = prompt.awaiting.clone();
        self.transcript.chat.push(Message::User {
            content: vec![UserContent::Text { text: input_text }],
        });
        self.status = StreamingStatus::Waiting;

        // Streaming runs as a detached async task and reports back to the app via a channel.
        // The task catches its own panics: a panic becomes a Failed event and
        // flows through the same salvage path as any other dead round.
        let cancel = self.cancel_token.clone();
        tokio::spawn(async move {
            let round = async {
                match harness.stream_prompt(prompt).await {
                    Ok(mut stream) => loop {
                        tokio::select! {
                            biased;
                            _ = cancel.cancelled() => break,
                            event = stream.next() => {
                                match event {
                                    Some(ev) => {
                                        result_sender
                                            .send(TaggedStreamEvent { generation, event: ev })
                                            .ok();
                                    }
                                    None => break,
                                }
                            }
                        }
                    },
                    Err(error) => {
                        // The stream never started; there is nothing to salvage
                        // beyond the folded user prompt, which on_stream_failed
                        // commits like any other failed round.
                        result_sender
                            .send(TaggedStreamEvent {
                                generation,
                                event: StreamEvent::Failed {
                                    message: error.to_string(),
                                    partial: empty_prompt_output(),
                                },
                            })
                            .ok();
                    }
                }
            };
            if let Err(panic) = AssertUnwindSafe(round).catch_unwind().await {
                result_sender
                    .send(TaggedStreamEvent {
                        generation,
                        event: StreamEvent::Failed {
                            message: format!("panicked: {}", panic_message(panic.as_ref())),
                            partial: empty_prompt_output(),
                        },
                    })
                    .ok();
            }
        });
        Ok(())
    }

    /// Fold a streamed event into the round state. Events of a dead
    /// generation are dropped without touching state.
    pub fn on_stream_event(&mut self, ev: TaggedStreamEvent, session: &mut Session) {
        if ev.generation != self.generation {
            return;
        }
        if !self.is_streaming() {
            // Prevent "stale" events from cancelled streams
            return;
        }

        let event = ev.event;
        match event {
            StreamEvent::Prompt { ev, worker_id } => {
                if let Some(id) = &worker_id {
                    if let Some(w) = self.worker_streams.get_mut(id) {
                        if let Some(status) = status::status_from_event(&ev) {
                            w.status = status;
                        }
                        w.last_event = Instant::now();
                    } else {
                        self.worker_streams.insert(
                            id.clone(),
                            WorkerStream {
                                last_event: Instant::now(),
                                status: status::status_from_event(&ev)
                                    .unwrap_or(StreamingStatus::Waiting),
                            },
                        );
                    }
                } else if !matches!(ev, PromptEvent::Error { .. }) {
                    // A master error is terminal, but the Failed event that
                    // follows owns the error status. Setting it here would
                    // flip is_streaming() off and drop that Failed event.
                    self.update_streaming_status(&ev);
                }
                self.accumulate_prompt_event(&ev, worker_id);
            }
            StreamEvent::Harness { ev } => {
                match &ev {
                    HarnessEvent::WorkerStart { id, parent_id, .. } => {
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
                    }
                    HarnessEvent::WorkerEnd { id } => {
                        self.live_workers.remove(id);
                        // Keep the entry: "done" must outlive the worker.
                        // An Error status must outlive it too; a worker that
                        // died mid-stream must not read as finished.
                        if let Some(w) = self.worker_streams.get_mut(id)
                            && w.status.is_running()
                        {
                            w.status = StreamingStatus::Done;
                        }
                    }
                    _ => {}
                }
                accumulate_harness_event(self, ev);
            }
            StreamEvent::End { output } => self.on_stream_end(output, session),
            StreamEvent::Failed { message, partial } => {
                self.on_stream_failed(message, partial, session)
            }
        }
        self.last_event = Instant::now();
    }

    fn on_stream_end(&mut self, output: PromptOutput, session: &mut Session) {
        self.pending_tool_calls.clear();
        // Worker entries persist: WorkerEnd has already marked them Done
        // and the status line needs them after the stream ends.

        self.status = StreamingStatus::Ready;

        self.commit_round(output, Author::AgentRound, session);
    }

    /// Commit the round as one node. [`PromptOutput`] is authoritative for
    /// the transcript content; the live fold contributes what the harness
    /// cannot carry: worker run metadata and transcripts of workers whose
    /// streams died mid-round.
    fn commit_round(&mut self, mut output: PromptOutput, author: Author, session: &mut Session) {
        let mut transcript = std::mem::take(&mut self.transcript);

        // The ledger view of a finished worker wins over the fold. A worker
        // with no ledger transcript streamed but died: its folded messages
        // are the only record, so they are completed for the next round.
        for (id, run) in transcript.workers.iter_mut() {
            match output.worker_messages.remove(id) {
                Some(ledger_messages) => run.messages = ledger_messages,
                None => synthesize_missing_results(&mut run.messages),
            }
        }
        // Workers the fold never saw keep their ledger transcripts with
        // bare metadata; the pipe guarantees WorkerStart before any of them.
        for (id, messages) in output.worker_messages {
            transcript.workers.entry(id).or_default().messages = messages;
        }

        transcript.chat = output.new_messages;
        transcript.commands = output.command_log;

        // Zero-valued usage means the provider reported nothing: no node stats.
        let stats = {
            let stats = RoundStats {
                master: output.usage,
                workers: output.worker_usage,
            };
            stats.has_values().then_some(stats)
        };
        session.append_node(
            author,
            transcript,
            output.campaign,
            stats,
            Some((output.end, output.next)),
        );
    }

    /// Terminal failure: the round died before producing a final response.
    ///
    /// The folded transcript is the only record of the partial round, so it
    /// is salvaged into the failure payload: unanswered tool calls get
    /// synthesized results, and the harness-salvaged campaign and finished
    /// worker transcripts land in the session like a normal round end. The
    /// next prompt then starts with the partial context.
    ///
    /// No failure message goes into the chat: only the engine writes user
    /// messages. The status line shows the failure.
    ///
    /// The payload patch is a bandaid: `partial.new_messages` arrives empty
    /// because the harness cannot reconstruct the partial master transcript,
    /// so the fold fills it. Harness-side recovery will fill the payload
    /// itself and delete the patch.
    fn on_stream_failed(&mut self, message: String, partial: PromptOutput, session: &mut Session) {
        let mut partial = partial;
        partial.end = RoundEnd::Failed {
            message: message.clone(),
        };
        partial.next = self.awaiting.next(&partial.end);

        let mut main = std::mem::take(&mut self.transcript.chat);
        synthesize_missing_results(&mut main);
        partial.new_messages = main;

        // The harness cannot reconstruct the partial master usage either:
        // the fold is the only record. Folded worker usage fills the gaps
        // the ledger never recorded; ledger values win on conflict.
        partial.usage = self.usage_by_agent.get(&None).copied().unwrap_or_default();
        for (id, usage) in &self.usage_by_agent {
            if let Some(id) = id {
                partial.worker_usage.entry(id.clone()).or_insert(*usage);
            }
        }

        // Workers without a ledger transcript streamed but died: their
        // folded messages are the only record.
        for (id, run) in self.transcript.workers.iter_mut() {
            if !partial.worker_messages.contains_key(id) {
                synthesize_missing_results(&mut run.messages);
                partial
                    .worker_messages
                    .insert(id.clone(), std::mem::take(&mut run.messages));
            }
        }

        self.commit_round(partial, Author::Engine, session);

        self.pending_tool_calls.clear();
        self.live_workers.clear();
        // Any worker still running died with the stream.
        for w in self.worker_streams.values_mut() {
            if w.status.is_running() {
                w.status = StreamingStatus::Error(message.clone());
            }
        }
        self.status = StreamingStatus::Error(message);
    }

    fn update_streaming_status(&mut self, event: &PromptEvent) {
        if let Some(status) = status::status_from_event(event) {
            self.status = status;
        }
    }

    fn accumulate_prompt_event(&mut self, event: &PromptEvent, worker_id: Option<WorkerId>) {
        fn last_assistant_message_content(
            messages: &mut Vec<Message>,
        ) -> &mut Vec<AssistantContent> {
            if messages
                .last_mut()
                .is_none_or(|m| !matches!(m, Message::Assistant { .. }))
            {
                messages.push(Message::Assistant {
                    content: Vec::new(),
                });
            }
            match messages.last_mut() {
                Some(Message::Assistant { content, .. }) => content,
                _ => unreachable!(),
            }
        }
        let pending_tool_calls = &mut self.pending_tool_calls;

        // Usage events touch no transcript state. Fold them first: the
        // message fold below borrows the transcript for the whole match.
        match event {
            PromptEvent::Usage { usage } => {
                *self.usage_by_agent.entry(worker_id).or_default() += *usage;
                return;
            }
            PromptEvent::FinalResponse { usage, .. } => {
                self.usage_by_agent.insert(worker_id, *usage);
                return;
            }
            _ => {}
        }

        // Only content-bearing events open an assistant message: a round
        // that dies before any output must leave no empty assistant message
        // in the folded transcript.
        let messages = self.transcript.messages_of_mut(worker_id);
        match event {
            PromptEvent::TextDelta { text } => {
                push_text_delta(text, last_assistant_message_content(messages))
            }
            PromptEvent::ReasoningDelta { id, reasoning } => {
                push_reasoning_delta(id, reasoning, last_assistant_message_content(messages))
            }
            PromptEvent::ReasoningBlock { reasoning: block } => {
                push_reasoning_block(block, last_assistant_message_content(messages))
            }
            PromptEvent::ToolCallBegin {
                id,
                internal_call_id,
                name,
            } => {
                let content = last_assistant_message_content(messages);
                push_tool_call_begin(id, internal_call_id, name, content);
                pending_tool_calls.insert(
                    internal_call_id.clone(),
                    PendingToolCall {
                        content_index: content.len() - 1,
                        arg_buffer: String::new(),
                    },
                );
            }
            PromptEvent::ToolCallDelta {
                id: _,
                text,
                internal_call_id,
            } => {
                if let Some(pending) = pending_tool_calls.get_mut(internal_call_id) {
                    update_pending_tool_call(
                        text,
                        pending,
                        last_assistant_message_content(messages),
                    );
                }
            }
            PromptEvent::ToolCall {
                tool_call: final_tool_call,
                internal_call_id,
            } => {
                push_tool_call(
                    pending_tool_calls.remove(internal_call_id),
                    final_tool_call,
                    last_assistant_message_content(messages),
                );
            }
            PromptEvent::ToolExecution { .. } => {}
            PromptEvent::ToolResult { tool_result, .. } => push_tool_result(tool_result, messages),
            PromptEvent::Usage { .. } | PromptEvent::FinalResponse { .. } => {}
            PromptEvent::Error { .. } => {
                // Informational only. A master error is terminal, and the
                // StreamEvent::Failed that follows commits the salvage
                // transcript plus an error marker. A worker error sets the
                // worker status; its parent agent reads the failure as a
                // failed tool result.
            }
        }
    }
}

pub struct PendingToolCall {
    /// Index into the assistant message's content Vec.
    content_index: usize,
    // Raw accumulated argument text.
    arg_buffer: String,
}

pub struct WorkerStream {
    pub status: StreamingStatus,
    pub last_event: Instant,
}

/// Fold harness events into the live transcript. Display and salvage data
/// only: nothing here commits; the committed node is built from
/// [`PromptOutput`] at round end.
fn accumulate_harness_event(streaming: &mut Streaming, event: HarnessEvent) {
    match event {
        HarnessEvent::Command { record } => streaming.transcript.commands.push(record),
        HarnessEvent::WorkerStart {
            id,
            name,
            title,
            prompt,
            parent_id,
        } => {
            let run = streaming.transcript.workers.entry(id).or_default();
            run.name = name;
            run.title = title;
            run.prompt = prompt.clone();
            run.parent = parent_id;
            // Seed the run with the worker prompt, matching the committed
            // shape of finished workers. The harness guarantees WorkerStart
            // before any worker stream event; the guard keeps a folded
            // prefix if that ordering ever breaks.
            if run.messages.is_empty() {
                run.messages.push(Message::User {
                    content: vec![UserContent::Text { text: prompt }],
                });
            }
        }
        HarnessEvent::WorkerEnd { id: _ } => {}
    }
}

fn push_text_delta(delta: &str, content: &mut Vec<AssistantContent>) {
    match content.last_mut() {
        Some(AssistantContent::Text { text }) => text.push_str(delta),
        _ => content.push(AssistantContent::Text {
            text: delta.to_string(),
        }),
    }
}

fn push_reasoning_delta(id: &Option<String>, delta: &str, content: &mut Vec<AssistantContent>) {
    match content.last_mut() {
        // NOTE: Reasoning looks for a block with matching reasoning ID, otherwise creates new block
        Some(AssistantContent::Reasoning { reasoning }) if &reasoning.id == id => {
            reasoning.text.push_str(delta);
        }
        _ => content.push(AssistantContent::Reasoning {
            reasoning: Reasoning {
                id: id.clone(),
                text: delta.to_string(),
                redacted: false,
            },
        }),
    }
}

fn push_reasoning_block(block: &Reasoning, content: &mut Vec<AssistantContent>) {
    match content.last_mut() {
        Some(AssistantContent::Reasoning { reasoning }) if reasoning.id == block.id => {
            *reasoning = block.clone();
        }
        _ => content.push(AssistantContent::Reasoning {
            reasoning: block.clone(),
        }),
    }
}

fn push_tool_call_begin(
    id: &str,
    internal_call_id: &str,
    name: &str,
    content: &mut Vec<AssistantContent>,
) {
    content.push(AssistantContent::ToolCall {
        tool_call: ToolCall {
            id: id.to_string(),
            // The final ToolCall event re-stamps this on replacement; the
            // placeholder must already carry it so a result can never
            // arrive to a keyless call.
            internal_call_id: internal_call_id.to_string(),
            function: ToolFunction {
                name: name.to_string(),
                arguments: serde_json::Value::Null,
            },
        },
    });
}

fn update_pending_tool_call(
    text: &str,
    pending: &mut PendingToolCall,
    content: &mut [AssistantContent],
) {
    pending.arg_buffer.push_str(text);
    if let AssistantContent::ToolCall { tool_call } = &mut content[pending.content_index] {
        tool_call.function.arguments = serde_json::from_str(&pending.arg_buffer)
            .unwrap_or(serde_json::Value::String(pending.arg_buffer.clone()))
    }
}

fn push_tool_call(
    pending_tool_call: Option<PendingToolCall>,
    final_tool_call: &ToolCall,
    content: &mut Vec<AssistantContent>,
) {
    if let Some(pending) = pending_tool_call {
        if let AssistantContent::ToolCall { tool_call } = &mut content[pending.content_index] {
            *tool_call = final_tool_call.clone();
        }
    } else {
        // No pending tool call, we can safely assume tool streaming is unsupported.
        content.push(AssistantContent::ToolCall {
            tool_call: final_tool_call.clone(),
        });
    }
}

fn push_tool_result(tool_result: &ToolResult, messages: &mut Vec<Message>) {
    messages.push(Message::User {
        content: vec![UserContent::ToolResult {
            result: tool_result.clone(),
        }],
    });
}

/// Empty salvage payload for a round that produced nothing to salvage.
pub(crate) fn empty_prompt_output() -> PromptOutput {
    PromptOutput {
        new_messages: Vec::new(),
        worker_messages: HashMap::new(),
        campaign: None,
        command_log: Vec::new(),
        usage: TokenUsage::default(),
        worker_usage: HashMap::new(),
        next: Awaiting::Message,
        end: RoundEnd::Completed { op: None },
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

/// Append synthetic results for tool calls that never got answered, so a
/// salvaged transcript stays complete: every call gets a result, and the
/// result reads (to the model on the next round, and to the renderer) as an
/// interruption error.
fn synthesize_missing_results(messages: &mut Vec<Message>) {
    let answered: HashSet<String> = messages
        .iter()
        .filter_map(|message| match message {
            Message::User { content } => Some(content.iter()),
            _ => None,
        })
        .flatten()
        .filter_map(|item| match item {
            UserContent::ToolResult { result } => Some(result.internal_call_id.clone()),
            _ => None,
        })
        .collect();

    let missing: Vec<ToolCall> = messages
        .iter()
        .filter_map(|message| match message {
            Message::Assistant { content, .. } => Some(content.iter()),
            _ => None,
        })
        .flatten()
        .filter_map(|item| match item {
            AssistantContent::ToolCall { tool_call }
                if !answered.contains(&tool_call.internal_call_id) =>
            {
                Some(tool_call.clone())
            }
            _ => None,
        })
        .collect();

    if missing.is_empty() {
        return;
    }

    let content = missing
        .into_iter()
        .map(|tool_call| {
            UserContent::ToolResult {
                result: ToolResult {
                    id: tool_call.id.clone(),
                    name: tool_call.function.name.clone(),
                    internal_call_id: tool_call.internal_call_id.clone(),
                    is_error: true,
                    content: vec![ToolResultContent::Text {
                        text: format!(
                            "{FAILURE_MARKER}Interrupted: the agent stream failed before this call was answered."
                        ),
                    }],
                },
            }
        })
        .collect();
    messages.push(Message::User { content });
}

#[cfg(test)]
mod salvage_tests {
    use super::*;

    fn assistant_call(internal_call_id: &str) -> Message {
        Message::Assistant {
            content: vec![AssistantContent::ToolCall {
                tool_call: ToolCall {
                    id: String::new(),
                    internal_call_id: internal_call_id.to_string(),
                    function: ToolFunction {
                        name: "worldsmith".to_string(),
                        arguments: serde_json::Value::Null,
                    },
                },
            }],
        }
    }

    fn answered_result(internal_call_id: &str) -> Message {
        Message::User {
            content: vec![UserContent::ToolResult {
                result: ToolResult {
                    id: String::new(),
                    name: "worldsmith".to_string(),
                    internal_call_id: internal_call_id.to_string(),
                    is_error: false,
                    content: vec![ToolResultContent::Text {
                        text: "ok".to_string(),
                    }],
                },
            }],
        }
    }

    fn is_synthesized_error(message: &Message, internal_call_id: &str) -> bool {
        match message {
            Message::User { content } => content.iter().any(|item| match item {
                UserContent::ToolResult { result } => {
                    result.internal_call_id == internal_call_id && result.is_error
                }
                _ => false,
            }),
            _ => false,
        }
    }

    #[test]
    fn synthesizes_results_for_unanswered_calls() {
        let mut messages = vec![
            assistant_call("call-1"),
            answered_result("call-1"),
            assistant_call("call-2"),
        ];
        synthesize_missing_results(&mut messages);

        let last = messages.last().expect("synthetic result missing");
        assert!(is_synthesized_error(last, "call-2"));
        // The answered call keeps its real result; nothing duplicates it.
        assert!(!is_synthesized_error(&messages[1], "call-1"));
    }

    #[test]
    fn no_change_when_every_call_is_answered() {
        let mut messages = vec![assistant_call("call-1"), answered_result("call-1")];
        let len = messages.len();
        synthesize_missing_results(&mut messages);
        assert_eq!(messages.len(), len);
    }

    #[test]
    fn error_and_final_events_add_no_assistant_message() {
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let mut streaming = Streaming::new(tx);

        streaming.accumulate_prompt_event(
            &PromptEvent::Error {
                message: "boom".to_string(),
            },
            None,
        );
        streaming.accumulate_prompt_event(
            &PromptEvent::FinalResponse {
                new_messages: vec![],
                usage: TokenUsage::default(),
            },
            None,
        );

        assert!(streaming.transcript.chat.is_empty());
    }

    #[test]
    fn usage_folds_and_final_response_replaces() {
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let mut streaming = Streaming::new(tx);
        let worker = WorkerId::new();

        streaming.accumulate_prompt_event(
            &PromptEvent::Usage {
                usage: TokenUsage {
                    input_tokens: 100,
                    output_tokens: 10,
                    ..Default::default()
                },
            },
            None,
        );
        assert_eq!(streaming.round_usage().input_tokens, 100);

        streaming.accumulate_prompt_event(
            &PromptEvent::Usage {
                usage: TokenUsage {
                    input_tokens: 50,
                    output_tokens: 5,
                    ..Default::default()
                },
            },
            Some(worker.clone()),
        );
        assert_eq!(streaming.round_usage().input_tokens, 150);

        // FinalResponse usage is authoritative over the summed Usage events.
        streaming.accumulate_prompt_event(
            &PromptEvent::FinalResponse {
                new_messages: vec![],
                usage: TokenUsage {
                    input_tokens: 40,
                    output_tokens: 4,
                    ..Default::default()
                },
            },
            Some(worker.clone()),
        );
        assert_eq!(
            streaming
                .usage_by_agent
                .get(&Some(worker))
                .unwrap()
                .input_tokens,
            40
        );
        assert_eq!(streaming.round_usage().input_tokens, 140);
    }
}

#[cfg(test)]
mod generation_tests {
    use super::*;

    fn failed_event(generation: u64, message: &str) -> TaggedStreamEvent {
        TaggedStreamEvent {
            generation,
            event: StreamEvent::Failed {
                message: message.to_string(),
                partial: empty_prompt_output(),
            },
        }
    }

    #[test]
    fn drops_events_of_stale_generations() {
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let mut streaming = Streaming::new(tx);
        let mut session = Session::default();

        // Simulate round 2 in flight: only generation 2 events may land.
        streaming.status = StreamingStatus::Waiting;
        streaming.generation = 2;

        streaming.on_stream_event(failed_event(1, "stale"), &mut session);

        assert!(matches!(streaming.status, StreamingStatus::Waiting));
        assert!(session.is_empty());

        streaming.on_stream_event(failed_event(2, "current"), &mut session);

        assert!(matches!(streaming.status, StreamingStatus::Error(_)));
        assert!(!session.is_empty());
    }
}
