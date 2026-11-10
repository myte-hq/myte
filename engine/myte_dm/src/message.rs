//! Owned, TS-exported mirror of the `rig` message types. Sessions store these, and the
//! harness converts them to and from `rig` at the edges of each round.
//!
//! The import from `rig` is lossy: images, audio, video and documents are dropped.
//! The provider data of assistant turns survives: their [`rig::Origin`] and the
//! [`rig::Native`] item of each block. `rig` needs both to replay a turn to the
//! model that wrote it.

use std::collections::{HashMap, VecDeque};

use ::rig::DynModel;
use ::rig::operation::Completion;
use rig::message as rig;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Convert `rig` history messages into myte [`Message`]s.
/// Lossy: non-text content such as images, audio and documents is dropped.
pub fn import_rig_messages(messages: Vec<rig::Message>) -> Vec<Message> {
    let mut messages = messages.into_iter().map(Message::from).collect::<Vec<_>>();
    stamp_correlation_keys(&mut messages);
    messages
}

/// Stamp matching `internal_call_id`s onto all [`ToolCall`] and [`ToolResult`] in the message list.
/// Rig's built in IDs are *not* unique for parallel tool calls and their results; this is a workaround.
/// The use case is to display results next to their origin tool calls in frontend.
/// Relies on the relative ordering of tool calls and tool results matching 1:1.
pub fn stamp_correlation_keys(messages: &mut [Message]) {
    let mut open: HashMap<String, VecDeque<String>> = HashMap::new();
    for message in messages {
        match message {
            Message::Assistant { content, .. } => {
                open.clear();
                for item in content.iter_mut() {
                    if let AssistantContent::ToolCall { tool_call } = item {
                        let key = nanoid::nanoid!();

                        open.entry(tool_call.id.clone())
                            .or_default()
                            .push_back(key.clone());
                        tool_call.internal_call_id = key;
                    }
                }
            }
            Message::User { content } => {
                for item in content.iter_mut() {
                    if let UserContent::ToolResult { result } = item {
                        let key = open
                            .get_mut(&result.id)
                            .and_then(VecDeque::pop_front)
                            // Result with no matching tool call; mint a new key.
                            .unwrap_or_else(|| nanoid::nanoid!());
                        result.internal_call_id = key;
                    }
                }
            }
            Message::System { .. } => {}
        }
    }
}

// ------- TYPE DEFINITIONS -------

/// A provider-agnostic chat message.
#[derive(Clone, Debug, Deserialize, Serialize, TS)]
#[ts(export_to = "dm/")]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Message {
    System {
        content: String,
    },
    User {
        content: Vec<UserContent>,
    },
    Assistant {
        content: Vec<AssistantContent>,
        /// The wire, provider and model that wrote the turn, as `rig` recorded it.
        /// `None` for a turn that the engine folded from a stream.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional, type = "unknown")]
        origin: Option<rig::Origin>,
    },
}

/// Describes the content of a message sent by "the user" (= our application)
#[derive(Clone, Debug, Deserialize, Serialize, TS)]
#[ts(export_to = "dm/")]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum UserContent {
    /// Text that the user wrote.
    Text {
        text: String,
    },
    /// A note from the engine to the model, for example about an interrupt or a failure.
    /// The model reads it as a fenced code block with the `engine` label, see [`note_block`].
    /// Clients show it apart from the text of the user.
    Note {
        text: String,
    },
    /// A confirmed character action: the start of the dungeon master phase of a turn.
    /// The model reads `text` as a note. See [turns](crate::session#turns).
    Action {
        proposal: crate::session::Proposal,
        text: String,
    },
    ToolResult {
        result: ToolResult,
    },
}

/// Describes the content of a message sent by the assistant (= the model).
#[derive(Clone, Debug, Deserialize, Serialize, TS)]
#[ts(export_to = "dm/")]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AssistantContent {
    Text {
        text: String,
        /// The provider item that `rig` decoded this block from.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional, type = "unknown")]
        native: Option<Box<rig::Native>>,
    },
    ToolCall {
        tool_call: ToolCall,
    },
    Reasoning {
        reasoning: Reasoning,
    },
}

/// Structured reasoning ("thinking") emitted by a model, as a single text block.
#[derive(Clone, Debug, Deserialize, Serialize, TS)]
#[ts(export_to = "dm/")]
pub struct Reasoning {
    /// Harness-generated block correlation key. Groups streaming reasoning
    /// deltas into blocks; not provider-supplied.
    pub id: Option<String>,
    /// The reasoning text, summaries included.
    pub text: String,
    /// Whether the provider withheld the reasoning text.
    #[serde(default, skip_serializing_if = "is_false")]
    pub redacted: bool,
    /// The provider item that `rig` decoded this block from: signatures,
    /// encrypted payloads and item ids.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional, type = "unknown")]
    pub native: Option<Box<rig::Native>>,
}

fn is_false(value: &bool) -> bool {
    !*value
}

/// Describes a tool call with an id and function to call, generally produced by a provider.
#[derive(Clone, Debug, Deserialize, Serialize, TS)]
#[ts(export_to = "dm/")]
pub struct ToolCall {
    /// The call's one identity: the provider's id, or one `rig` issued
    /// when the provider sent none. Not guaranteed to be unique per tool call.
    pub id: String,
    /// Harness-generated correlation key, guaranteed to be unique
    /// per tool call and may match one ToolResult.
    pub internal_call_id: String,
    /// Function name and JSON arguments requested by the model.
    pub function: ToolFunction,
    /// The provider item that `rig` decoded this call from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional, type = "unknown")]
    pub native: Option<Box<rig::Native>>,
}

/// Describes a tool function to call with a name and arguments, generally produced by a provider.
#[derive(Clone, Debug, Deserialize, Serialize, TS)]
#[ts(export_to = "dm/")]
pub struct ToolFunction {
    /// Tool/function name to invoke.
    pub name: String,
    /// JSON arguments for the tool/function.
    #[ts(type = "unknown")]
    pub arguments: serde_json::Value,
}

/// Tool result content containing information about a tool call and it's resulting content.
#[derive(Clone, Debug, Deserialize, Serialize, TS)]
#[ts(export_to = "dm/")]
pub struct ToolResult {
    /// ID of the tool call this result answers.
    pub id: String,
    /// Name of the executed tool, required by providers to replay the result.
    pub name: String,
    /// Harness-provided internal call id for correlation with tool calls.
    pub internal_call_id: String,
    /// Whether the tool call this result answers failed, was refused,
    /// or never ran.
    pub is_error: bool,
    /// One or more content items produced by the tool.
    pub content: Vec<ToolResultContent>,
}

/// Describes the content of a tool result.
#[derive(Clone, Debug, Deserialize, Serialize, TS)]
#[ts(export_to = "dm/")]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ToolResultContent {
    Text { text: String },
}

impl Message {
    /// A user message with one text item.
    pub fn user_text(text: &str) -> Self {
        Message::User {
            content: vec![UserContent::Text {
                text: text.to_string(),
            }],
        }
    }

    /// Whether this message converts into a `rig` message:
    /// content-less messages must never reach the outbound history conversion.
    pub fn has_content(&self) -> bool {
        match self {
            Message::System { .. } => true,
            Message::User { content } => !content.is_empty(),
            Message::Assistant { content, .. } => !content.is_empty(),
        }
    }

    /// This message without the reasoning of an assistant turn that `target` did not write.
    ///
    /// `rig` replays the reasoning of a turn from another model, or of a turn with no
    /// origin, as answer text. The model then reads its old reasoning as things it said,
    /// and starts to write its reasoning into its answers. The reasoning of a turn that
    /// `target` wrote stays: `rig` sends it in its own field, or drops it.
    pub fn without_foreign_reasoning(self, target: &Target) -> Self {
        match self {
            Message::Assistant { content, origin } if !target.wrote(origin.as_ref()) => {
                Message::Assistant {
                    content: content
                        .into_iter()
                        .filter(|item| !matches!(item, AssistantContent::Reasoning { .. }))
                        .collect(),
                    origin,
                }
            }
            message => message,
        }
    }
}

/// The provider and model that a round sends its history to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    /// The provider descriptor name of the wire, as in [`rig::Origin::provider`].
    pub provider: String,
    /// The model id that the wire addresses, as in [`rig::Origin::model`].
    pub model: String,
}

impl Target {
    pub fn of(model: &DynModel<Completion>) -> Self {
        Target {
            provider: model.name().to_string(),
            model: model.id().unwrap_or_default().to_string(),
        }
    }

    /// Whether `target` wrote a turn of `origin`. `rig` also compares the wire API, and
    /// on some Claude models the tools and system prompt. A turn that passes here but
    /// fails there keeps its reasoning, and `rig` sends that reasoning as text.
    fn wrote(&self, origin: Option<&rig::Origin>) -> bool {
        origin.is_some_and(|origin| origin.provider == self.provider && origin.model == self.model)
    }
}

/// The text that the model reads for a [`UserContent::Note`]: a code block with the `engine`
/// label. The fence is longer than any run of backticks in the note, so the note cannot
/// close its own block.
pub fn note_block(note: &str) -> String {
    let longest = note.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    let fence = "`".repeat(longest.max(2) + 1);
    format!("{fence}engine\n{note}\n{fence}")
}

/// The note of a text that [`note_block`] made.
fn parse_note_block(text: &str) -> Option<&str> {
    let fence_len = text.find(|c| c != '`')?;
    let (fence, rest) = text.split_at(fence_len);
    let body = rest.strip_prefix("engine\n")?;
    let note = body.strip_suffix(fence)?.strip_suffix('\n')?;
    (fence_len >= 3).then_some(note)
}

// ------- INBOUND: Rig to Myte --------

// Drop what myte does not use, but keep all that a follow-up prompt needs to send the
// message back through rig.

impl From<rig::Message> for Message {
    fn from(value: rig::Message) -> Self {
        match value {
            rig::Message::System { content } => Message::System { content },
            rig::Message::User { content } => Message::User {
                content: content.into_iter().flat_map(user_content_inbound).collect(),
            },
            rig::Message::Assistant(rig::AssistantMessage {
                content, origin, ..
            }) => Message::Assistant {
                content: content
                    .into_iter()
                    .flat_map(assistant_content_inbound)
                    .collect(),
                origin,
            },
        }
    }
}

fn user_content_inbound(content: rig::UserContent) -> Option<UserContent> {
    match content {
        rig::UserContent::Text(text) => Some(match parse_note_block(&text.text) {
            Some(note) => UserContent::Note {
                text: note.to_string(),
            },
            None => UserContent::Text { text: text.text },
        }),
        rig::UserContent::ToolResult(result) => Some(UserContent::ToolResult {
            result: ToolResult::from(result),
        }),
        rig::UserContent::Image(..)
        | rig::UserContent::Audio(..)
        | rig::UserContent::Video(..)
        | rig::UserContent::Document(..) => None,
    }
}

fn assistant_content_inbound(content: rig::AssistantContent) -> Option<AssistantContent> {
    match content {
        rig::AssistantContent::Text(text) => Some(AssistantContent::Text {
            text: text.text,
            native: text.native.map(Box::new),
        }),
        rig::AssistantContent::ToolCall(tool_call) => Some(AssistantContent::ToolCall {
            tool_call: ToolCall::from(tool_call),
        }),
        rig::AssistantContent::Reasoning(reasoning) => Some(AssistantContent::Reasoning {
            reasoning: Reasoning {
                id: None,
                text: reasoning.text,
                redacted: reasoning.redacted,
                native: reasoning.native.map(Box::new),
            },
        }),
        // Images and provider-only items are not mirrored.
        _ => None,
    }
}

impl From<rig::ToolCall> for ToolCall {
    fn from(value: rig::ToolCall) -> Self {
        ToolCall {
            id: value.id.to_string(),
            // Stamped later by `stamp_correlation_keys`.
            internal_call_id: String::new(),
            function: ToolFunction {
                name: value.function.name.to_string(),
                arguments: serde_json::Value::Object(value.function.arguments),
            },
            native: value.native.map(Box::new),
        }
    }
}

impl From<rig::ToolResult> for ToolResult {
    fn from(value: rig::ToolResult) -> Self {
        ToolResult {
            id: value.call.to_string(),
            name: value.name.to_string(),
            // Stamped later by `stamp_correlation_keys`.
            internal_call_id: String::new(),
            is_error: value.is_error,
            content: value
                .content
                .into_iter()
                .flat_map(|content| match content {
                    rig::ToolResultContent::Text(text) => {
                        Some(ToolResultContent::Text { text: text.text })
                    }
                    rig::ToolResultContent::Image(..) | rig::ToolResultContent::Json { .. } => None,
                })
                .collect(),
        }
    }
}

// ------- OUTBOUND: Myte to Rig --------

impl From<Message> for rig::Message {
    fn from(value: Message) -> Self {
        match value {
            Message::System { content } => rig::Message::System { content },
            Message::User { content } => rig::Message::User {
                content: content.into_iter().map(user_content_outbound).collect(),
            },
            Message::Assistant { content, origin } => {
                let mut message = rig::AssistantMessage::new(
                    content
                        .into_iter()
                        .map(assistant_content_outbound)
                        .collect(),
                );
                message.origin = origin;
                rig::Message::Assistant(message)
            }
        }
    }
}

fn user_content_outbound(content: UserContent) -> rig::UserContent {
    match content {
        UserContent::Text { text } => rig::UserContent::Text(rig::Text::new(text)),
        UserContent::Note { text } | UserContent::Action { text, .. } => {
            rig::UserContent::Text(rig::Text::new(note_block(&text)))
        }
        UserContent::ToolResult { result } => rig::UserContent::ToolResult(rig::ToolResult {
            call: rig::CallId::from_wire(result.id),
            name: tool_name(result.name),
            content: result
                .content
                .into_iter()
                .map(|content| match content {
                    ToolResultContent::Text { text } => {
                        rig::ToolResultContent::Text(rig::Text::new(text))
                    }
                })
                .collect(),
            is_error: result.is_error,
        }),
    }
}

fn assistant_content_outbound(content: AssistantContent) -> rig::AssistantContent {
    match content {
        AssistantContent::Text { text, native } => {
            let mut text = rig::Text::new(text);
            text.native = native.map(|native| *native);
            rig::AssistantContent::Text(text)
        }
        AssistantContent::Reasoning { reasoning } => {
            rig::AssistantContent::Reasoning(rig::Reasoning {
                text: reasoning.text,
                redacted: reasoning.redacted,
                native: reasoning.native.map(|native| *native),
            })
        }
        AssistantContent::ToolCall { tool_call } => {
            let mut call = rig::ToolCall::new(
                rig::CallId::from_wire(tool_call.id),
                rig::ToolFunction::new(
                    tool_name(tool_call.function.name),
                    tool_call.function.arguments,
                ),
            );
            call.native = tool_call.native.map(|native| *native);
            rig::AssistantContent::ToolCall(call)
        }
    }
}

/// A tool name as `rig` requires it: never empty, so a corrupted mirror
/// falls back to a placeholder instead of failing the history export.
fn tool_name(name: String) -> rig::ToolName {
    rig::ToolName::new(name).unwrap_or_else(|_| {
        rig::ToolName::new("unknown").expect("ToolName::new must accept the non-empty fallback")
    })
}

#[cfg(test)]
mod outbound_tests {
    use super::*;

    #[test]
    fn tool_result_round_trip() {
        let rig_result = rig::ToolResult {
            call: rig::CallId::from_wire("call_1"),
            name: rig::ToolName::new("set_campaign_title").unwrap(),
            content: vec![rig::ToolResultContent::Text(rig::Text::new("done"))],
            is_error: false,
        };

        let myte = ToolResult::from(rig_result.clone());
        assert_eq!(myte.id, "call_1");
        assert_eq!(myte.name, "set_campaign_title");

        let outbound = user_content_outbound(UserContent::ToolResult { result: myte });
        let rig::UserContent::ToolResult(result) = outbound else {
            panic!("expected a tool result");
        };
        assert_eq!(result.call, rig_result.call);
        assert_eq!(result.name, rig_result.name);
        assert_eq!(result.content, rig_result.content);
    }

    fn round_trip(content: UserContent) -> UserContent {
        user_content_inbound(user_content_outbound(content)).unwrap()
    }

    #[test]
    fn a_note_reaches_the_model_as_an_engine_block() {
        let rig::UserContent::Text(text) = user_content_outbound(UserContent::Note {
            text: "The user interrupted the round.".to_string(),
        }) else {
            panic!("expected text");
        };
        assert_eq!(text.text, "```engine\nThe user interrupted the round.\n```");
    }

    #[test]
    fn a_note_survives_the_round_trip() {
        for note in ["plain", "with ``` a fence", "````", "two\nlines", ""] {
            let content = round_trip(UserContent::Note {
                text: note.to_string(),
            });
            assert!(
                matches!(&content, UserContent::Note { text } if text == note),
                "{content:?}"
            );
        }
    }

    #[test]
    fn a_note_cannot_close_its_own_block() {
        assert_eq!(note_block("a ```` b"), "`````engine\na ```` b\n`````");
    }

    #[test]
    fn plain_text_stays_text() {
        for text in [
            "hi",
            "```rust\nfn x() {}\n```",
            "```engine",
            "``engine\nx\n``",
        ] {
            let content = round_trip(UserContent::Text {
                text: text.to_string(),
            });
            assert!(
                matches!(&content, UserContent::Text { text: t } if t == text),
                "{content:?}"
            );
        }
    }
}
