//! The record of a checkpoint: every node, the undone nodes and the agent contexts, as one
//! markdown text. The Dungeon Doctor reads the record of its patient as the extra context of
//! its rounds, see `myte_dm::extra`.
//!
//! Each heading starts a section of the outline that the engine builds. Every text that can
//! hold headings of its own goes into a fenced block, so the outline shows only the record
//! structure. A heading that marks trouble holds `failed`, `error` or `fault`.

use std::fmt::Write;

use myte_dm::message::{AssistantContent, Message, ToolResultContent, UserContent};
use myte_dm::round::AgentContext;
use myte_dm::session::{Awaiting, RoundEnd, SessionOp};
use serde::Serialize;

use crate::session::checkpoint::{Checkpoint, Node, NodeKind, Round};
use crate::session::transcript::WorkerRun;

/// The record of `checkpoint`. `path` holds the stamps of its ancestors, root first.
pub fn render(checkpoint: &Checkpoint, path: &[&str]) -> String {
    let mut record = Record::default();
    record.patient(checkpoint, path);
    for (index, node) in checkpoint.nodes().iter().enumerate() {
        record.node(&format!("Node {}", index + 1), node, 1);
    }
    if !checkpoint.undone().is_empty() {
        record.heading(1, "Undone");
        record
            .line("The user undid these nodes. They came after the last live round, oldest first.");
        for (index, node) in checkpoint.undone().iter().rev().enumerate() {
            record.node(&format!("Undone {}", index + 1), node, 2);
        }
    }
    record.contexts();
    record.out
}

#[derive(Default)]
struct Record<'a> {
    out: String,
    /// The distinct agent contexts, in first-seen order.
    contexts: Vec<&'a AgentContext>,
}

impl<'a> Record<'a> {
    fn heading(&mut self, level: usize, title: &str) {
        if !self.out.is_empty() && !self.out.ends_with("\n\n") {
            self.out.push('\n');
        }
        let _ = writeln!(self.out, "{} {title}\n", "#".repeat(level));
    }

    fn line(&mut self, text: &str) {
        let _ = writeln!(self.out, "{text}");
    }

    /// A fenced block that no line of `text` can close.
    fn block(&mut self, label: &str, text: &str) {
        let longest = (text.split(|c| c != '`').map(str::len).max()).unwrap_or(0);
        let fence = "`".repeat(longest.max(2) + 1);
        let _ = writeln!(self.out, "{fence}{label}\n{}\n{fence}", text.trim_end());
    }

    fn patient(&mut self, checkpoint: &Checkpoint, path: &[&str]) {
        self.heading(1, "Patient");
        let stamp = checkpoint.stamp().unwrap_or("(open)");
        self.line(&format!("- Stamp: {stamp}"));
        self.line(&format!("- Game mode: {}", snake(&checkpoint.mode)));
        self.line(&format!("- Created: {}", checkpoint.created_at));
        match path {
            [] => self.line("- The root checkpoint of the session."),
            path => self.line(&format!("- Path from the root: {}", path.join(" > "))),
        }
        let count = |kind: fn(&NodeKind) -> bool| {
            (checkpoint.nodes().iter())
                .filter(|node| kind(node.kind()))
                .count()
        };
        self.line(&format!(
            "- Nodes: {} rounds, {} faults, {} imports. Undone: {}.",
            count(|kind| matches!(kind, NodeKind::Round(..))),
            count(|kind| matches!(kind, NodeKind::Fault { .. })),
            count(|kind| matches!(kind, NodeKind::Import { .. })),
            checkpoint.undone().len(),
        ));
        if let Some(failure) = checkpoint.last_failure() {
            self.line(&format!("- Last failure: {failure}"));
        }
        self.heading(2, "Opened with");
        self.awaiting(&checkpoint.initial);
    }

    fn awaiting(&mut self, awaiting: &Awaiting) {
        match awaiting {
            Awaiting::Kickoff {
                context,
                message,
                author,
            } => {
                self.line(&format!("A kickoff by {author}."));
                if !context.trim().is_empty() {
                    self.line("Context:");
                    self.block("text", context);
                }
                if let Some(message) = message {
                    self.line("Message:");
                    self.block("text", message);
                }
            }
            other => self.line(&awaiting_text(other)),
        }
    }

    fn node(&mut self, name: &str, node: &'a Node, level: usize) {
        let at = node.at();
        match node.kind() {
            NodeKind::Round(round) => {
                let state = match &round.end {
                    RoundEnd::Completed { .. } => "completed",
                    RoundEnd::Failed { .. } => "failed",
                    RoundEnd::Interrupted => "interrupted",
                };
                let persona = (round.transcript.context.as_ref())
                    .map_or("Master", |context| context.persona.as_str());
                self.heading(
                    level,
                    &format!("{name} · Round · {persona} · {state} · {at}"),
                );
                self.round(round, level + 1);
            }
            NodeKind::Fault { message } => {
                self.heading(level, &format!("{name} · Fault · {at}"));
                self.line("The round stopped before the engine could end it. Nothing of it reached the chat.");
                self.block("text", message);
            }
            NodeKind::Import { key, .. } => {
                self.heading(level, &format!("{name} · Import · {at}"));
                self.line(&format!(
                    "The user imported the campaign file `{key}`. It replaced the campaign."
                ));
            }
            NodeKind::Lock { stamp } => {
                self.heading(level, &format!("{name} · Lock · {at}"));
                self.line(&format!("The checkpoint locked with the stamp: {stamp}"));
            }
        }
    }

    fn round(&mut self, round: &'a Round, level: usize) {
        let transcript = &round.transcript;
        self.heading(level, "End");
        self.line(&format!("- End: {}", end_text(&round.end)));
        self.line(&format!("- Next: {}", awaiting_text(&round.next)));
        self.line(&format!(
            "- Campaign edit: {}",
            if round.campaign.is_some() {
                "yes"
            } else {
                "no"
            }
        ));
        if let Some(stats) = round.stats.as_ref().filter(|stats| stats.has_values()) {
            let total = stats.total();
            self.line(&format!(
                "- Tokens: {} in ({} cached), {} out, all agents",
                total.input_tokens, total.cached_input_tokens, total.output_tokens
            ));
        }
        if let Some(context) = &transcript.context {
            let index = self.context_index(context);
            self.line(&format!("- Master context: Context {index}"));
        }

        self.heading(level, "Master chat");
        self.chat(&transcript.chat, level + 1);

        for (id, run) in &transcript.workers {
            let failed = worker_failed(run);
            let title = format!(
                "Worker {} [{id}]{} · {}",
                run.name,
                if failed { " · error" } else { "" },
                run.title
            );
            self.heading(level, &title);
            if let Some(parent) = &run.parent {
                self.line(&format!("- Called by worker [{parent}]"));
            }
            if let Some(context) = &run.context {
                let index = self.context_index(context);
                self.line(&format!("- Context: Context {index}"));
            }
            self.chat(&run.messages, level + 1);
        }

        if !transcript.commands.is_empty() {
            let failed = transcript.commands.iter().any(|command| !command.success);
            self.heading(
                level,
                if failed {
                    "Commands · error"
                } else {
                    "Commands"
                },
            );
            for command in &transcript.commands {
                let agent = (command.worker_id.as_ref())
                    .map_or("master".to_string(), |id| format!("worker [{id}]"));
                let state = match (command.success, command.mutated) {
                    (false, _) => "failed",
                    (true, true) => "changed the campaign",
                    (true, false) => "ok",
                };
                self.line(&format!(
                    "- `{}` by {agent}: {} ({state})",
                    command.name, command.summary
                ));
            }
        }
    }

    fn chat(&mut self, chat: &[Message], level: usize) {
        if chat.is_empty() {
            self.line("(no messages)");
        }
        for message in chat {
            match message {
                Message::System { content } => {
                    self.heading(level, "System");
                    self.block("text", content);
                }
                Message::User { content } => {
                    for item in content {
                        match item {
                            UserContent::Text { text } => {
                                self.heading(level, "User");
                                self.block("text", text);
                            }
                            UserContent::Note { text } => {
                                self.heading(level, "Engine note");
                                self.block("text", text);
                            }
                            UserContent::Action { text, .. } => {
                                self.heading(level, "Confirmed action");
                                self.block("text", text);
                            }
                            UserContent::ToolResult { result } => {
                                let error = if result.is_error { " · error" } else { "" };
                                self.heading(
                                    level,
                                    &format!("Result `{}` [{}]{error}", result.name, result.id),
                                );
                                for ToolResultContent::Text { text } in &result.content {
                                    self.block("text", text);
                                }
                            }
                        }
                    }
                }
                Message::Assistant { content, .. } => {
                    for item in content {
                        match item {
                            AssistantContent::Text { text, .. } => {
                                self.heading(level, "Reply");
                                self.block("markdown", text);
                            }
                            AssistantContent::Reasoning { reasoning } => {
                                self.heading(level, "Reasoning");
                                if reasoning.redacted {
                                    self.line("(the provider withheld the reasoning)");
                                } else {
                                    self.block("text", &reasoning.text);
                                }
                            }
                            AssistantContent::ToolCall { tool_call } => {
                                let function = &tool_call.function;
                                self.heading(
                                    level,
                                    &format!("Call `{}` [{}]", function.name, tool_call.id),
                                );
                                let args = serde_json::to_string_pretty(&function.arguments)
                                    .unwrap_or_default();
                                self.block("json", &args);
                            }
                        }
                    }
                }
            }
        }
    }

    /// The 1-based number of `context` among the distinct contexts.
    fn context_index(&mut self, context: &'a AgentContext) -> usize {
        match self.contexts.iter().position(|known| *known == context) {
            Some(index) => index + 1,
            None => {
                self.contexts.push(context);
                self.contexts.len()
            }
        }
    }

    fn contexts(&mut self) {
        if self.contexts.is_empty() {
            return;
        }
        self.heading(1, "Contexts");
        self.line(
            "The rendered context of each agent, as the agent got it. Rounds name them by number.",
        );
        for (index, context) in std::mem::take(&mut self.contexts).into_iter().enumerate() {
            self.heading(
                2,
                &format!(
                    "Context {} · {} · {} · thinking {}",
                    index + 1,
                    context.persona,
                    context.model_id,
                    snake(&context.thinking)
                ),
            );
            self.heading(3, &format!("Preamble `{}`", context.preamble.template));
            self.block("markdown", &context.preamble.text);
            for doc in &context.docs {
                self.heading(3, &format!("Doc `{}`", doc.template));
                self.block("markdown", &doc.text);
            }
            if !context.tools.is_empty() {
                self.heading(3, "Tools");
                for tool in &context.tools {
                    self.heading(4, &format!("Tool `{}`", tool.name));
                    self.block("text", &tool.description);
                    let parameters =
                        serde_json::to_string_pretty(&tool.parameters).unwrap_or_default();
                    self.block("json", &parameters);
                }
            }
        }
    }
}

/// A worker run with a failed tool result.
fn worker_failed(run: &WorkerRun) -> bool {
    has_tool_errors(&run.messages)
}

/// `true` when a tool result in `chat` is an error.
pub fn has_tool_errors(chat: &[Message]) -> bool {
    chat.iter().any(|message| match message {
        Message::User { content } => content
            .iter()
            .any(|item| matches!(item, UserContent::ToolResult { result } if result.is_error)),
        _ => false,
    })
}

/// `true` when a tool call of any agent in `round` failed.
pub fn round_has_tool_errors(round: &Round) -> bool {
    let transcript = &round.transcript;
    has_tool_errors(&transcript.chat)
        || transcript.workers.values().any(worker_failed)
        || transcript.commands.iter().any(|command| !command.success)
}

fn end_text(end: &RoundEnd) -> String {
    match end {
        RoundEnd::Completed { op: None } => "completed".to_string(),
        RoundEnd::Completed {
            op: Some(SessionOp::Checkpoint {
                stamp, game_mode, ..
            }),
        } => {
            let mode = game_mode
                .as_ref()
                .map_or("the same mode".to_string(), snake);
            format!("completed, and opened a checkpoint in {mode} with the stamp: {stamp}")
        }
        RoundEnd::Completed {
            op: Some(SessionOp::Choices { choices, .. }),
        } => format!("completed with {} choices", choices.len()),
        RoundEnd::Completed {
            op: Some(SessionOp::Propose { proposal }),
        } => format!("completed, and proposed the action: {}", proposal.text),
        RoundEnd::Completed {
            op: Some(SessionOp::EndTurn { stamp }),
        } => format!("completed, and ended the turn with the stamp: {stamp}"),
        RoundEnd::Failed { message, cause } => {
            format!("failed, cause {}: {message}", snake(cause))
        }
        RoundEnd::Interrupted => "interrupted by the user".to_string(),
    }
}

fn awaiting_text(awaiting: &Awaiting) -> String {
    match awaiting {
        Awaiting::Message => "a message".to_string(),
        Awaiting::FollowUp => "a follow-up after an interrupt".to_string(),
        Awaiting::Choice { choices, .. } => format!("a pick of {} choices", choices.len()),
        Awaiting::Commit { .. } => "a confirm of an action".to_string(),
        Awaiting::Resolve { .. } => "a continue of the dungeon master phase".to_string(),
        Awaiting::Kickoff { .. } => "a kickoff".to_string(),
        Awaiting::Recover { failures, auto, .. } => format!(
            "a recovery after {failures} failed rounds in a row, {}",
            if *auto { "automatic" } else { "by the user" }
        ),
        Awaiting::Nothing => "nothing".to_string(),
    }
}

/// The serde name of a unit enum variant, for example `edit`.
fn snake<T: Serialize>(value: &T) -> String {
    match serde_json::to_value(value) {
        Ok(serde_json::Value::String(name)) => name,
        _ => "unknown".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use myte_dm::extra::ExtraContext;
    use myte_dm::message::{ToolCall, ToolFunction, ToolResult};
    use myte_dm::session::FailureCause;

    use super::*;
    use crate::session::checkpoint::tests::{completed, round};

    fn call_and_error() -> Vec<Message> {
        vec![
            Message::user_text("# make a dragon"),
            Message::Assistant {
                content: vec![AssistantContent::ToolCall {
                    tool_call: ToolCall {
                        id: "c1".to_string(),
                        internal_call_id: String::new(),
                        function: ToolFunction {
                            name: "search".to_string(),
                            arguments: serde_json::json!({ "query": "```dragon" }),
                        },
                        native: None,
                    },
                }],
                origin: None,
            },
            Message::User {
                content: vec![UserContent::ToolResult {
                    result: ToolResult {
                        id: "c1".to_string(),
                        name: "search".to_string(),
                        internal_call_id: String::new(),
                        is_error: true,
                        content: vec![ToolResultContent::Text {
                            text: "## no index\n````\nboom".to_string(),
                        }],
                    },
                }],
            },
        ]
    }

    fn patient() -> Checkpoint {
        let mut checkpoint = Checkpoint::default();
        checkpoint.append_round(completed());
        let end = RoundEnd::Failed {
            message: "stream cut".to_string(),
            cause: FailureCause::Transient,
        };
        let mut failed = round(end.clone(), Awaiting::Message.next(&end));
        failed.transcript.chat = call_and_error();
        checkpoint.append_round(failed);
        checkpoint.append_round(completed());
        checkpoint.undo(&mut String::new());
        checkpoint.fault("no engine".to_string());
        checkpoint.lock("Broken".to_string());
        checkpoint
    }

    #[test]
    fn the_outline_shows_the_record_structure_only() {
        let checkpoint = patient();
        let text = render(&checkpoint, &["Start"]);
        let extra = ExtraContext::new(&text);
        let titles: Vec<String> = (extra.sections().iter())
            .map(|section| {
                let title = section.title.split(" · 20").next().unwrap();
                format!("{} {title}", "#".repeat(section.level))
            })
            .collect();
        assert_eq!(
            titles,
            [
                "# Patient",
                "## Opened with",
                "# Node 1 · Round · Master · completed",
                "## End",
                "## Master chat",
                "# Node 2 · Round · Master · failed",
                "## End",
                "## Master chat",
                "### User",
                "### Call `search` [c1]",
                "### Result `search` [c1] · error",
                "# Node 3 · Fault",
                "# Node 4 · Lock",
                "# Undone",
                "## Undone 1 · Round · Master · completed",
                "### End",
                "### Master chat",
            ]
        );
        assert!(text.contains("- Last failure: no engine"));
        assert!(text.contains("- Path from the root: Start"));
        assert!(text.contains("## no index\n````\nboom"));
    }

    #[test]
    fn a_round_with_a_failed_result_has_tool_errors() {
        let checkpoint = patient();
        let rounds: Vec<bool> = checkpoint.rounds().map(round_has_tool_errors).collect();
        assert_eq!(rounds, [false, true]);
    }
}
