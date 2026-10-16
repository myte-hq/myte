//! The agent context of a chat pane: the rendered preamble and context docs of the latest
//! round of an agent, as markdown, then its tools, then a marker row. A tool shows its
//! description as markdown and its parameters schema in a frame, like a tool call. Find draws these rows above the
//! messages, in the order that the agent gets them. See [`crate::components::find`].
//!
//! The head line names the round and the sizes of the context and of the messages. The agent
//! does not get it, so it is not part of the rows, and find pins it above them.
//!
//! The latest round is the round in flight, else the last round node of the anchor checkpoint
//! that holds the agent. The round in flight counts only when the anchor is the cursor. A node never changes after it is made, and the round in flight gets its
//! context once, so the page builds again only when its source, its context or the width
//! changes.

use myte_dm::round::AgentContext;
use myte_dm::session::{HistoryLoad, history_load};
use myte_dm::tools::WorkerId;
use ratatui::prelude::*;
use unicode_width::UnicodeWidthStr;

use crate::components::transcript::{TOOL_BORDER, TOOL_CONTENT};
use crate::session::transcript::{context_bytes, tool_bytes};
use crate::session::{CheckpointId, NodeId, Round, SessionIdentity};
use crate::state::AppData;
use crate::ui::MID_DOT;
use crate::ui::json::json_text;
use crate::ui::markdown;
use crate::ui::wrap::{bordered_lines, wrap_and_tint};

const HEADER: Style = Style::new().fg(Color::Magenta).add_modifier(Modifier::BOLD);
const NOTE: Style = Style::new()
    .fg(Color::DarkGray)
    .add_modifier(Modifier::ITALIC);
const MARKER: &str = "━━ Messages ";

/// The round that the context comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Source {
    /// A committed round, with its 1-based number in the checkpoint.
    Node(NodeId, usize),
    /// The round in flight, by streaming generation.
    Live(u64),
}

/// Everything that the rows depend on.
#[derive(Debug, Clone, PartialEq, Eq)]
struct PageKey {
    session: SessionIdentity,
    source: Option<Source>,
    has_context: bool,
    width: u16,
}

/// What the head line says about the context.
#[derive(Debug, Clone, Default)]
struct Head {
    /// `None` with no round yet.
    round: Option<String>,
    /// `None` with no context recorded.
    context: Option<ContextFacts>,
}

#[derive(Debug, Clone)]
struct ContextFacts {
    persona: String,
    model_id: String,
    bytes: usize,
}

pub struct ContextView {
    /// The worker to show. `None` shows the master agent.
    target: Option<WorkerId>,
    key: Option<PageKey>,
    head: Head,
    lines: Vec<Line<'static>>,
    /// Increases each time that `lines` changes.
    version: u64,
}

impl ContextView {
    pub fn new(target: Option<WorkerId>) -> Self {
        Self {
            target,
            key: None,
            head: Head::default(),
            lines: Vec::new(),
            version: 0,
        }
    }

    /// Bring the rows up to date with `data`. Without a change, this costs one walk over
    /// the nodes of the checkpoint.
    pub fn sync(&mut self, data: &AppData, anchor: &CheckpointId, width: u16) {
        let (source, context) = latest(data, anchor, self.target.as_ref());
        let key = PageKey {
            session: data.session.identity(),
            source,
            has_context: context.is_some(),
            width,
        };
        if self.key.as_ref() == Some(&key) {
            return;
        }
        self.lines = page_lines(key.source.is_some(), context, width.into());
        self.head = Head {
            round: key.source.as_ref().map(|source| match source {
                Source::Node(_, n) => format!("Round {n}"),
                Source::Live(_) => "Live round".to_string(),
            }),
            context: context.map(|context| ContextFacts {
                persona: context.persona.clone(),
                model_id: context.model_id.clone(),
                bytes: context_bytes(context),
            }),
        };
        self.key = Some(key);
        self.version += 1;
    }

    /// The rows, marker included, as of the last sync.
    pub fn lines(&self) -> &[Line<'static>] {
        &self.lines
    }

    pub fn version(&self) -> u64 {
        self.version
    }

    /// The round, the persona and the model, then the sizes of the context and of
    /// `messages` bytes of history, then the [`HistoryLoad`] of the history.
    pub fn head_line(&self, messages: usize) -> Line<'static> {
        let mut spans = vec!["Context".magenta().bold()];
        let Some(round) = &self.head.round else {
            return Line::from(spans);
        };
        spans.extend([MID_DOT.gray(), round.clone().bold()]);
        let context_size = match &self.head.context {
            Some(context) => {
                spans.extend([
                    MID_DOT.gray(),
                    context.persona.clone().yellow(),
                    MID_DOT.gray(),
                    context.model_id.clone().cyan(),
                    MID_DOT.gray(),
                    format!("context {}", size(context.bytes)).gray(),
                ]);
                context.bytes
            }
            None => 0,
        };
        spans.extend([
            MID_DOT.gray(),
            format!("messages {}", size(messages)).gray(),
            MID_DOT.gray(),
            load_span(history_load(messages, context_size)),
        ]);
        Line::from(spans)
    }
}

/// The name of `load`, in the style of its level.
pub fn load_span(load: HistoryLoad) -> Span<'static> {
    let (name, style) = match load {
        HistoryLoad::Light => ("light", Style::new().fg(Color::Gray).italic()),
        HistoryLoad::Medium => ("medium", Style::new().fg(Color::Cyan)),
        HistoryLoad::Loaded => ("loaded", Style::new().fg(Color::Blue).bold()),
        HistoryLoad::Bloated => (
            "bloated",
            Style::new().fg(Color::Magenta).bold().underlined(),
        ),
    };
    Span::styled(name, style)
}

/// The latest round of the agent, and its context.
fn latest<'a>(
    data: &'a AppData,
    anchor: &CheckpointId,
    target: Option<&WorkerId>,
) -> (Option<Source>, Option<&'a AgentContext>) {
    let streaming = &data.streaming;
    let live = data.session.cursor == *anchor
        && streaming.is_streaming()
        && target.is_none_or(|worker| streaming.workers().any(|live| live.id == worker));
    if live {
        return (
            Some(Source::Live(streaming.generation)),
            streaming.context(target),
        );
    }
    let Some(checkpoint) = data.session.tree.get(anchor) else {
        return (None, None);
    };
    let rounds: Vec<(&NodeId, &Round)> = checkpoint
        .nodes()
        .iter()
        .filter_map(|node| node.round().map(|round| (node.id(), round)))
        .collect();
    let found = rounds.iter().enumerate().rev().find(|(_, (_, round))| {
        target.is_none_or(|worker| round.transcript.workers.contains_key(worker))
    });
    match found {
        Some((n, (id, round))) => (
            Some(Source::Node((*id).clone(), n + 1)),
            context_of(round, target),
        ),
        None => (None, None),
    }
}

fn context_of<'a>(round: &'a Round, target: Option<&WorkerId>) -> Option<&'a AgentContext> {
    match target {
        None => round.transcript.context.as_ref(),
        Some(worker) => round.transcript.workers.get(worker)?.context.as_ref(),
    }
}

/// A header per template with its text as markdown, a header per tool with its description
/// and parameters, then the marker row.
fn page_lines(has_round: bool, context: Option<&AgentContext>, width: usize) -> Vec<Line<'static>> {
    let wrap = |line: Line<'static>| wrap_and_tint(Text::from(line), width, Style::default());
    let mut lines = Vec::new();

    match (has_round, context) {
        (false, _) => lines.push(Line::styled("No rounds yet.", NOTE)),
        (true, None) => lines.push(Line::styled(
            "No context recorded for this agent in this round.",
            NOTE,
        )),
        (true, Some(context)) => {
            let count = context.docs.len();
            let docs = std::iter::once(("Preamble".to_string(), &context.preamble)).chain(
                (context.docs.iter().enumerate())
                    .map(|(i, doc)| (format!("Doc {}/{count}", i + 1), doc)),
            );
            for (n, (label, doc)) in docs.enumerate() {
                if n > 0 {
                    lines.push(Line::default());
                }
                let header = format!("━━ {label} · {} · {}", doc.template, size(doc.text.len()));
                lines.extend(wrap(Line::styled(header, HEADER)));
                if doc.text.trim().is_empty() {
                    lines.push(Line::styled("(blank)", NOTE));
                    continue;
                }
                let text = doc.text.replace('\t', "    ");
                lines.extend(wrap_and_tint(
                    markdown::render(&text, width),
                    width,
                    Style::default(),
                ));
            }
            let count = context.tools.len();
            for (n, tool) in context.tools.iter().enumerate() {
                lines.push(Line::default());
                let header = format!(
                    "━━ Tool {}/{count} · {} · {}",
                    n + 1,
                    tool.name,
                    size(tool_bytes(tool))
                );
                lines.extend(wrap(Line::styled(header, HEADER)));
                if !tool.description.trim().is_empty() {
                    let text = tool.description.replace('\t', "    ");
                    lines.extend(wrap_and_tint(
                        markdown::render(&text, width),
                        width,
                        Style::default(),
                    ));
                    lines.push(Line::default());
                }
                lines.extend(bordered_lines(
                    json_text(&tool.parameters),
                    width,
                    Some(vec![Span::styled("Parameters", TOOL_BORDER.bold())]),
                    TOOL_BORDER,
                    TOOL_CONTENT,
                ));
            }
        }
    }

    lines.push(Line::default());
    let rule = "━".repeat(width.saturating_sub(MARKER.width()));
    lines.push(Line::styled(format!("{MARKER}{rule}"), HEADER));
    lines.push(Line::default());
    lines
}

pub fn size(bytes: usize) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    }
}

#[cfg(test)]
mod tests {
    use myte_dm::event::{HarnessEvent, StreamEvent};

    use super::*;
    use crate::components::transcript::tests::{feed, live_events, round};
    use crate::session::Session;
    use crate::session::checkpoint::tests::completed;
    use myte_dm::round::ToolDoc;

    use crate::state::streaming::tests::context;
    use crate::testing::app_data;
    use crate::ui::find::row_text;

    fn session_with(docs: &[Option<&str>]) -> Session {
        let mut session = Session::default();
        for doc in docs {
            let mut round: Round = completed();
            round.transcript.context = doc.map(|doc| context("Lore Master", doc));
            session.append_round(round);
        }
        session
    }

    fn rows(view: &ContextView) -> Vec<String> {
        view.lines().iter().map(row_text).collect()
    }

    fn head(view: &ContextView) -> String {
        row_text(&view.head_line(0))
    }

    #[test]
    fn the_head_line_is_not_a_row_and_names_the_load_of_the_history() {
        let data = app_data(session_with(&[Some("0123456789")]));
        let mut view = ContextView::new(None);
        view.sync(&data, &data.session.cursor, 80);
        let bytes = "You are Lore Master.".len() + 10;
        assert!(head(&view).ends_with(&format!("context {bytes} B · messages 0 B · light")));
        assert!(!rows(&view).iter().any(|row| row.contains("Round 1")));

        let load = |messages: usize| {
            row_text(&view.head_line(messages))
                .rsplit(' ')
                .next()
                .unwrap()
                .to_string()
        };
        let budget = myte_dm::session::HISTORY_BASE + bytes / 2;
        assert_eq!(load(budget - 1), "light");
        assert_eq!(load(budget), "medium");
        assert_eq!(load(2 * budget), "loaded");
        assert_eq!(load(8 * budget), "bloated");
    }

    #[test]
    fn the_docs_render_as_markdown_above_the_marker() {
        let data = app_data(session_with(&[Some("The **gate** opens.")]));
        let mut view = ContextView::new(None);
        view.sync(&data, &data.session.cursor, 40);
        let rows = rows(&view);
        let at = |prefix: &str| rows.iter().position(|row| row.starts_with(prefix));
        assert!(at("━━ Preamble") < at("━━ Doc 1/1"), "{rows:?}");
        assert!(at("The gate opens.") < at(MARKER), "{rows:?}");
        let marker = &rows[at(MARKER).unwrap()];
        assert_eq!(marker.width(), 40);
    }

    #[test]
    fn the_tools_follow_the_docs_and_count_in_the_context_size() {
        let mut session = session_with(&[Some("doc")]);
        let mut round: Round = completed();
        let mut cx = context("Lore Master", "doc");
        cx.tools.push(ToolDoc {
            name: "offer_choices".to_string(),
            description: "Schedules **choices**.".to_string(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": { "choices": { "type": "array" } },
            }),
        });
        round.transcript.context = Some(cx.clone());
        session.append_round(round);
        let data = app_data(session);
        let mut view = ContextView::new(None);
        view.sync(&data, &data.session.cursor, 60);

        let rows = rows(&view);
        let at = |prefix: &str| {
            (rows
                .iter()
                .position(|row| row.trim_start_matches(['│', ' ']).starts_with(prefix)))
            .unwrap_or_else(|| panic!("no {prefix:?} in {rows:?}"))
        };
        assert!(at("━━ Doc 1/1") < at("━━ Tool 1/1 · offer_choices"));
        assert!(at("━━ Tool 1/1") < at("Schedules choices."));
        assert!(at("Schedules choices.") < at("┌─ Parameters"));
        assert!(at("┌─ Parameters") < at("choices:"));
        assert!(at("choices:") < at(MARKER));
        let bytes = context_bytes(&cx);
        assert!(bytes > "You are Lore Master.doc".len());
        assert!(head(&view).contains(&format!("context {}", size(bytes))));
    }

    #[test]
    fn only_the_latest_round_shows() {
        let data = app_data(session_with(&[Some("first gate"), Some("second gate")]));
        let mut view = ContextView::new(None);
        view.sync(&data, &data.session.cursor, 80);
        let rows = rows(&view);
        assert!(head(&view).contains("Round 2"));
        assert!(rows.iter().any(|row| row == "second gate"));
        assert!(!rows.iter().any(|row| row == "first gate"));
    }

    #[test]
    fn a_latest_round_with_no_context_says_so() {
        let data = app_data(session_with(&[Some("a"), None]));
        let mut view = ContextView::new(None);
        view.sync(&data, &data.session.cursor, 80);
        assert!(
            rows(&view)
                .iter()
                .any(|row| row.starts_with("No context recorded"))
        );
    }

    #[test]
    fn the_round_in_flight_replaces_the_latest_round() {
        let mut data = app_data(session_with(&[Some("a")]));
        let mut view = ContextView::new(None);
        view.sync(&data, &data.session.cursor, 80);
        let before = view.version();
        view.sync(&data, &data.session.cursor, 80);
        assert_eq!(view.version(), before);

        for event in live_events() {
            feed(&mut data, None, event);
        }
        let event = StreamEvent::from(HarnessEvent::AgentContext {
            worker_id: None,
            context: context("Lore Master", "live gate"),
        });
        data.streaming.on_stream_event(event, &mut data.session);
        view.sync(&data, &data.session.cursor, 80);
        assert_ne!(view.version(), before);
        let rows = rows(&view);
        assert!(head(&view).contains("Live round"));
        assert!(rows.iter().any(|row| row == "live gate"));
    }

    #[test]
    fn a_worker_shows_the_latest_round_that_holds_it() {
        let worker = WorkerId::new();
        let mut session = Session::default();
        let mut first = round(0, Some(&worker));
        first.transcript.workers[&worker].context = Some(context("Scout", "scout gate"));
        session.append_round(first);
        session.append_round(round(1, None));
        let data = app_data(session);

        let mut view = ContextView::new(Some(worker));
        view.sync(&data, &data.session.cursor, 80);
        let rows = rows(&view);
        assert!(head(&view).contains("Round 1"));
        assert!(rows.iter().any(|row| row == "scout gate"));
    }
}
