//! The transcript fold: one agent run, rebuilt from its stream events.
//!
//! The engine keeps one fold per agent in round-shared state. A completed run has an
//! authoritative transcript in its `FinalResponse`, so the fold is not used. When a run
//! dies first, the fold is the only record of its work. [`TranscriptFold::finish`] turns
//! it into a transcript that a provider accepts as history.
//!
//! `rig` yields the tool results of a turn only after the whole batch of calls resolves.
//! A run that dies mid-batch never yields the results of the calls that did resolve, but
//! their effects already apply. The engine gets these results earlier, from an agent hook,
//! as settled results (see [`RoundLedger::settle_call`](crate::round::RoundLedger::settle_call)).
//! `finish` uses them to answer the calls that have no result in the fold.
//!
//! Clients can also use a fold for live display, through [`TranscriptFold::messages`].

use std::collections::{HashMap, HashSet};

use crate::event::PromptEvent;
use crate::message::{
    AssistantContent, Message, Reasoning, ToolCall, ToolFunction, ToolResult, ToolResultContent,
    UserContent,
};
use crate::usage::TokenUsage;

/// The tool result text for a call that the run never answered.
pub const UNANSWERED_CALL: &str = "No result: the round stopped before this call returned.";

/// Folds the [`PromptEvent`]s of one agent run into messages and a token count.
#[derive(Debug, Default, Clone)]
pub struct TranscriptFold {
    messages: Vec<Message>,
    usage: TokenUsage,
    /// Argument text of tool calls that started to stream and did not finish,
    /// by correlation key.
    pending: HashMap<String, String>,
}

impl TranscriptFold {
    /// A fold whose first message is the input text of the run.
    pub fn new(input_text: &str) -> Self {
        Self {
            messages: vec![Message::User {
                content: vec![UserContent::Text {
                    text: input_text.to_string(),
                }],
            }],
            ..Default::default()
        }
    }

    /// The messages folded so far. Tool calls that are still streaming show
    /// their partial arguments.
    pub fn messages(&self) -> &[Message] {
        &self.messages
    }

    /// The token usage folded so far: the sum of the `Usage` events, or the
    /// usage of the `FinalResponse` once it arrives.
    pub fn usage(&self) -> TokenUsage {
        self.usage
    }

    /// Fold one event. Only events with content open an assistant message.
    pub fn feed(&mut self, event: &PromptEvent) {
        match event {
            PromptEvent::TextDelta { text } => push_text_delta(text, self.assistant_content()),
            PromptEvent::ReasoningDelta { id, reasoning } => {
                push_reasoning_delta(id, reasoning, self.assistant_content())
            }
            PromptEvent::ReasoningBlock { reasoning } => {
                push_reasoning_block(reasoning, self.assistant_content())
            }
            PromptEvent::ToolCallBegin {
                id,
                name,
                internal_call_id,
            } => {
                self.assistant_content().push(AssistantContent::ToolCall {
                    tool_call: ToolCall {
                        id: id.clone(),
                        internal_call_id: internal_call_id.clone(),
                        function: ToolFunction {
                            name: name.clone(),
                            arguments: serde_json::Value::Null,
                        },
                    },
                });
                self.pending.insert(internal_call_id.clone(), String::new());
            }
            PromptEvent::ToolCallDelta {
                text,
                internal_call_id,
                ..
            } => {
                let Some(buffer) = self.pending.get_mut(internal_call_id) else {
                    return;
                };
                buffer.push_str(text);
                if let Some(call) = find_call_mut(&mut self.messages, internal_call_id) {
                    call.function.arguments = serde_json::from_str(buffer)
                        .unwrap_or_else(|_| serde_json::Value::String(buffer.clone()));
                }
            }
            PromptEvent::ToolCall {
                tool_call,
                internal_call_id,
            } => {
                self.pending.remove(internal_call_id);
                match find_call_mut(&mut self.messages, internal_call_id) {
                    Some(call) => *call = tool_call.clone(),
                    None => self.assistant_content().push(AssistantContent::ToolCall {
                        tool_call: tool_call.clone(),
                    }),
                }
            }
            PromptEvent::ToolResult { tool_result, .. } => self.push_tool_result(tool_result),
            PromptEvent::Usage { usage } => self.usage += *usage,
            PromptEvent::FinalResponse { usage, .. } => self.usage = *usage,
            PromptEvent::ToolExecution { .. } | PromptEvent::Error { .. } => {}
        }
    }

    /// Close the fold into a transcript that a provider accepts as history:
    ///
    /// 1. Drop the tool calls that never finished streaming. They have no valid arguments.
    /// 2. Drop assistant messages that are empty after step 1.
    /// 3. Answer each remaining call that has no result: with its result from `settled`
    ///    when there is one, otherwise with an error result.
    ///
    /// `settled` holds the results of the calls of this run that resolved, in any order.
    /// A settled result matches a call by the provider id. Results of calls that already
    /// have a result are ignored.
    pub fn finish(mut self, settled: Vec<ToolResult>) -> (Vec<Message>, TokenUsage) {
        self.drop_unfinished_calls();
        answer_open_calls(&mut self.messages, settled);
        (self.messages, self.usage)
    }

    fn assistant_content(&mut self) -> &mut Vec<AssistantContent> {
        if !matches!(self.messages.last(), Some(Message::Assistant { .. })) {
            self.messages.push(Message::Assistant {
                content: Vec::new(),
            });
        }
        match self.messages.last_mut() {
            Some(Message::Assistant { content }) => content,
            _ => unreachable!("an assistant message was pushed above"),
        }
    }

    /// Results of one turn share one user message, as in a `FinalResponse`.
    fn push_tool_result(&mut self, result: &ToolResult) {
        let item = UserContent::ToolResult {
            result: result.clone(),
        };
        match self.messages.last_mut() {
            Some(Message::User { content }) if holds_only_results(content) => content.push(item),
            _ => self.messages.push(Message::User {
                content: vec![item],
            }),
        }
    }

    fn drop_unfinished_calls(&mut self) {
        let pending = std::mem::take(&mut self.pending);
        for message in &mut self.messages {
            if let Message::Assistant { content } = message {
                content.retain(|item| match item {
                    AssistantContent::ToolCall { tool_call } => {
                        !pending.contains_key(&tool_call.internal_call_id)
                    }
                    _ => true,
                });
            }
        }
        self.messages.retain(
            |message| !matches!(message, Message::Assistant { content } if content.is_empty()),
        );
    }
}

fn holds_only_results(content: &[UserContent]) -> bool {
    !content.is_empty()
        && content
            .iter()
            .all(|item| matches!(item, UserContent::ToolResult { .. }))
}

fn find_call_mut<'a>(
    messages: &'a mut [Message],
    internal_call_id: &str,
) -> Option<&'a mut ToolCall> {
    messages
        .iter_mut()
        .rev()
        .filter_map(|message| match message {
            Message::Assistant { content } => Some(content.iter_mut()),
            _ => None,
        })
        .flatten()
        .find_map(|item| match item {
            AssistantContent::ToolCall { tool_call }
                if tool_call.internal_call_id == internal_call_id =>
            {
                Some(tool_call)
            }
            _ => None,
        })
}

fn push_text_delta(delta: &str, content: &mut Vec<AssistantContent>) {
    match content.last_mut() {
        Some(AssistantContent::Text { text }) => text.push_str(delta),
        _ => content.push(AssistantContent::Text {
            text: delta.to_string(),
        }),
    }
}

/// A delta joins the last block when the reasoning ids match. Otherwise it opens a new block.
fn push_reasoning_delta(id: &Option<String>, delta: &str, content: &mut Vec<AssistantContent>) {
    match content.last_mut() {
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

/// Append one user message with a result for each tool call that has no result, in call
/// order. A call takes the first settled result with its provider id, or else an error result.
fn answer_open_calls(messages: &mut Vec<Message>, mut settled: Vec<ToolResult>) {
    let answered: HashSet<&str> = messages
        .iter()
        .filter_map(|message| match message {
            Message::User { content } => Some(content.iter()),
            _ => None,
        })
        .flatten()
        .filter_map(|item| match item {
            UserContent::ToolResult { result } => Some(result.internal_call_id.as_str()),
            _ => None,
        })
        .collect();

    let content: Vec<UserContent> = messages
        .iter()
        .filter_map(|message| match message {
            Message::Assistant { content } => Some(content.iter()),
            _ => None,
        })
        .flatten()
        .filter_map(|item| match item {
            AssistantContent::ToolCall { tool_call }
                if !answered.contains(tool_call.internal_call_id.as_str()) =>
            {
                let result = match settled.iter().position(|result| result.id == tool_call.id) {
                    Some(index) => ToolResult {
                        internal_call_id: tool_call.internal_call_id.clone(),
                        ..settled.remove(index)
                    },
                    None => unanswered(tool_call),
                };
                Some(UserContent::ToolResult { result })
            }
            _ => None,
        })
        .collect();

    if !content.is_empty() {
        messages.push(Message::User { content });
    }
}

fn unanswered(tool_call: &ToolCall) -> ToolResult {
    ToolResult {
        id: tool_call.id.clone(),
        name: tool_call.function.name.clone(),
        internal_call_id: tool_call.internal_call_id.clone(),
        is_error: true,
        content: vec![ToolResultContent::Text {
            text: UNANSWERED_CALL.to_string(),
        }],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(key: &str) -> ToolCall {
        ToolCall {
            id: format!("provider-{key}"),
            internal_call_id: key.to_string(),
            function: ToolFunction {
                name: "worldsmith".to_string(),
                arguments: serde_json::json!({ "title": "t" }),
            },
        }
    }

    fn begin(key: &str) -> PromptEvent {
        PromptEvent::ToolCallBegin {
            id: key.to_string(),
            name: "worldsmith".to_string(),
            internal_call_id: key.to_string(),
        }
    }

    fn finished(key: &str) -> PromptEvent {
        PromptEvent::ToolCall {
            tool_call: call(key),
            internal_call_id: key.to_string(),
        }
    }

    fn settled(key: &str, text: &str) -> ToolResult {
        ToolResult {
            id: format!("provider-{key}"),
            name: "worldsmith".to_string(),
            internal_call_id: String::new(),
            is_error: false,
            content: vec![ToolResultContent::Text {
                text: text.to_string(),
            }],
        }
    }

    fn result(key: &str) -> PromptEvent {
        PromptEvent::ToolResult {
            tool_result: ToolResult {
                internal_call_id: key.to_string(),
                ..settled(key, "ok")
            },
            internal_call_id: key.to_string(),
        }
    }

    fn result_text(result: &ToolResult) -> &str {
        match &result.content[..] {
            [ToolResultContent::Text { text }] => text,
            other => panic!("expected one text item, got {other:?}"),
        }
    }

    fn text(text: &str) -> PromptEvent {
        PromptEvent::TextDelta {
            text: text.to_string(),
        }
    }

    fn usage(input_tokens: u64) -> TokenUsage {
        TokenUsage {
            input_tokens,
            ..Default::default()
        }
    }

    fn fold(events: &[PromptEvent]) -> TranscriptFold {
        let mut fold = TranscriptFold::new("in");
        for event in events {
            fold.feed(event);
        }
        fold
    }

    fn results(message: &Message) -> Vec<&ToolResult> {
        match message {
            Message::User { content } => content
                .iter()
                .filter_map(|item| match item {
                    UserContent::ToolResult { result } => Some(result),
                    _ => None,
                })
                .collect(),
            _ => Vec::new(),
        }
    }

    fn calls(messages: &[Message]) -> Vec<&ToolCall> {
        messages
            .iter()
            .filter_map(|message| match message {
                Message::Assistant { content } => Some(content.iter()),
                _ => None,
            })
            .flatten()
            .filter_map(|item| match item {
                AssistantContent::ToolCall { tool_call } => Some(tool_call),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn the_input_is_the_first_message() {
        let (messages, _) = fold(&[text("hello")]).finish(Vec::new());
        assert!(matches!(&messages[0], Message::User { content }
            if matches!(&content[0], UserContent::Text { text } if text == "in")));
        assert!(matches!(&messages[1], Message::Assistant { .. }));
    }

    #[test]
    fn error_and_final_events_add_no_assistant_message() {
        let fold = fold(&[
            PromptEvent::Error {
                message: "boom".to_string(),
                cause: crate::session::FailureCause::Transient,
            },
            PromptEvent::FinalResponse {
                new_messages: vec![],
                usage: TokenUsage::default(),
            },
        ]);
        assert_eq!(fold.messages().len(), 1);
    }

    #[test]
    fn deltas_fill_the_arguments_of_a_streaming_call() {
        let fold = fold(&[
            begin("k1"),
            PromptEvent::ToolCallDelta {
                id: "k1".to_string(),
                text: "{\"title\":".to_string(),
                internal_call_id: "k1".to_string(),
            },
            PromptEvent::ToolCallDelta {
                id: "k1".to_string(),
                text: "\"t\"}".to_string(),
                internal_call_id: "k1".to_string(),
            },
        ]);
        assert_eq!(
            calls(fold.messages())[0].function.arguments,
            serde_json::json!({ "title": "t" })
        );
    }

    #[test]
    fn the_finished_call_replaces_its_placeholder() {
        let fold = fold(&[begin("k1"), finished("k1")]);
        let calls = calls(fold.messages());
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].id, "provider-k1");
    }

    #[test]
    fn results_of_one_turn_share_one_message() {
        let fold = fold(&[finished("k1"), finished("k2"), result("k1"), result("k2")]);
        assert_eq!(fold.messages().len(), 3);
        assert_eq!(results(&fold.messages()[2]).len(), 2);
    }

    #[test]
    fn finish_answers_calls_with_no_result() {
        let (messages, _) =
            fold(&[finished("k1"), result("k1"), text("again"), finished("k2")]).finish(Vec::new());

        let last = results(messages.last().unwrap());
        assert_eq!(last.len(), 1);
        assert_eq!(last[0].internal_call_id, "k2");
        assert_eq!(last[0].id, "provider-k2");
        assert!(last[0].is_error);
        assert!(!results(&messages[2])[0].is_error);
    }

    #[test]
    fn finish_answers_a_call_with_its_settled_result() {
        let (messages, _) =
            fold(&[finished("k1"), finished("k2")]).finish(vec![settled("k1", "the gate is open")]);

        let last = results(messages.last().unwrap());
        assert_eq!(last.len(), 2);
        assert_eq!(last[0].internal_call_id, "k1");
        assert!(!last[0].is_error);
        assert_eq!(result_text(last[0]), "the gate is open");
        assert_eq!(last[1].internal_call_id, "k2");
        assert_eq!(result_text(last[1]), UNANSWERED_CALL);
    }

    #[test]
    fn settled_results_follow_the_call_order() {
        let (messages, _) = fold(&[finished("k1"), finished("k2")])
            .finish(vec![settled("k2", "second"), settled("k1", "first")]);

        let last = results(messages.last().unwrap());
        assert_eq!(result_text(last[0]), "first");
        assert_eq!(result_text(last[1]), "second");
    }

    #[test]
    fn a_settled_result_does_not_replace_a_folded_result() {
        let (messages, _) =
            fold(&[finished("k1"), result("k1")]).finish(vec![settled("k1", "stale")]);

        assert_eq!(messages.len(), 3);
        let answered = results(&messages[2]);
        assert_eq!(answered.len(), 1);
        assert_eq!(result_text(answered[0]), "ok");
    }

    #[test]
    fn finish_changes_nothing_when_every_call_has_a_result() {
        let before = fold(&[finished("k1"), result("k1")]);
        let count = before.messages().len();
        let (messages, _) = before.finish(Vec::new());
        assert_eq!(messages.len(), count);
    }

    #[test]
    fn finish_drops_calls_that_never_finished_streaming() {
        let (messages, _) = fold(&[text("let me"), finished("k1"), begin("k2")]).finish(Vec::new());

        let calls = calls(&messages);
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].internal_call_id, "k1");
        let answered = results(messages.last().unwrap());
        assert_eq!(answered.len(), 1);
        assert_eq!(answered[0].internal_call_id, "k1");
    }

    #[test]
    fn finish_drops_an_assistant_message_left_empty() {
        let (messages, _) = fold(&[finished("k1"), result("k1"), begin("k2")]).finish(Vec::new());
        assert_eq!(messages.len(), 3);
        assert!(matches!(messages.last(), Some(Message::User { .. })));
    }

    #[test]
    fn usage_sums_and_the_final_response_replaces_it() {
        let mut fold = fold(&[
            PromptEvent::Usage { usage: usage(100) },
            PromptEvent::Usage { usage: usage(50) },
        ]);
        assert_eq!(fold.usage().input_tokens, 150);

        fold.feed(&PromptEvent::FinalResponse {
            new_messages: vec![],
            usage: usage(40),
        });
        assert_eq!(fold.usage().input_tokens, 40);
    }
}
