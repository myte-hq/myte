use indexmap::IndexMap;
use myte_dm::message::{AssistantContent, Message, ToolResultContent, UserContent};
use myte_dm::round::{AgentContext, CommandRecord, RoundStep, ToolDoc};
use myte_dm::tools::WorkerId;
use serde::{Deserialize, Serialize};

/// Everything a single round gathered.
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct Transcript {
    /// Main chat with the master agent.
    pub chat: Vec<Message>,
    /// Worker run data, including message output.
    pub workers: IndexMap<WorkerId, WorkerRun>,
    /// Commands invoked by any agent for this round.
    pub commands: Vec<CommandRecord>,
    /// Worker starts, commands and worker ends of all agents, in the order they happened.
    /// Sessions from before this field have none.
    #[serde(default)]
    pub steps: Vec<RoundStep>,
    /// The rendered context of the master agent. Sessions from before this field have none.
    #[serde(default)]
    pub context: Option<AgentContext>,
}

impl Transcript {
    pub fn messages_of(&self, worker_id: Option<&WorkerId>) -> Option<&Vec<Message>> {
        match worker_id {
            Some(id) => self.workers.get(id).map(|w| &w.messages),
            None => Some(&self.chat),
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct WorkerRun {
    pub name: String,
    pub title: String,
    pub prompt: String,
    pub parent: Option<WorkerId>,
    pub messages: Vec<Message>,
    /// The rendered context of the worker agent. Sessions from before this field have none.
    #[serde(default)]
    pub context: Option<AgentContext>,
}

/// The bytes of the preamble, the docs and the tools of `context`.
pub fn context_bytes(context: &AgentContext) -> usize {
    context.preamble.text.len()
        + context.docs.iter().map(|doc| doc.text.len()).sum::<usize>()
        + context.tools.iter().map(tool_bytes).sum::<usize>()
}

/// The bytes of the name, the description and the parameters of `tool`, as compact JSON.
pub fn tool_bytes(tool: &ToolDoc) -> usize {
    tool.name.len() + tool.description.len() + json_bytes(&tool.parameters)
}

/// The bytes of text that `message` adds to the history of an agent: text, notes,
/// reasoning, tool names, tool arguments as compact JSON, and tool results.
/// A proxy for tokens.
pub fn message_bytes(message: &Message) -> usize {
    match message {
        Message::System { content } => content.len(),
        Message::User { content } => content
            .iter()
            .map(|item| match item {
                UserContent::Text { text } | UserContent::Note { text } => text.len(),
                UserContent::ToolResult { result } => (result.content.iter())
                    .map(|ToolResultContent::Text { text }| text.len())
                    .sum(),
            })
            .sum(),
        Message::Assistant { content, .. } => content
            .iter()
            .map(|item| match item {
                AssistantContent::Text { text, .. } => text.len(),
                AssistantContent::Reasoning { reasoning } => reasoning.text.len(),
                AssistantContent::ToolCall { tool_call } => {
                    let function = &tool_call.function;
                    function.name.len() + json_bytes(&function.arguments)
                }
            })
            .sum(),
    }
}

/// The length of the compact JSON of `value`, with no allocation.
fn json_bytes(value: &serde_json::Value) -> usize {
    struct Count(usize);

    impl std::io::Write for Count {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0 += buf.len();
            Ok(buf.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    let mut count = Count(0);
    serde_json::to_writer(&mut count, value).ok();
    count.0
}

#[cfg(test)]
mod tests {
    use myte_dm::message::{ToolCall, ToolFunction, ToolResult};
    use serde_json::json;

    use super::*;

    #[test]
    fn message_bytes_count_text_and_tool_traffic() {
        assert_eq!(message_bytes(&Message::user_text("gate")), 4);
        let call = Message::Assistant {
            content: vec![
                AssistantContent::Text {
                    text: "ok".to_string(),
                    native: None,
                },
                AssistantContent::ToolCall {
                    tool_call: ToolCall {
                        id: "a".to_string(),
                        internal_call_id: "a".to_string(),
                        function: ToolFunction {
                            name: "look".to_string(),
                            arguments: json!({ "at": "mill" }),
                        },
                        native: None,
                    },
                },
            ],
            origin: None,
        };
        assert_eq!(message_bytes(&call), 2 + 4 + r#"{"at":"mill"}"#.len());
        let result = Message::User {
            content: vec![UserContent::ToolResult {
                result: ToolResult {
                    id: "a".to_string(),
                    name: "look".to_string(),
                    internal_call_id: "a".to_string(),
                    is_error: false,
                    content: vec![ToolResultContent::Text {
                        text: "An old mill.".to_string(),
                    }],
                },
            }],
        };
        assert_eq!(message_bytes(&result), 12);
    }
}
