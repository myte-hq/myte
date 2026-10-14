//! The agent context of a chat pane: the rendered preamble and context docs of the latest
//! round of an agent, as markdown, then a marker row. Find draws these rows above the
//! messages, in the order that the agent gets them. See [`crate::components::find`].
//!
//! The latest round is the round in flight, else the last round node of the checkpoint that
//! holds the agent. A node never changes after it is made, and the round in flight gets its
//! context once, so the page builds again only when its source, its context or the width
//! changes.

use myte_dm::round::AgentContext;
use myte_dm::tools::WorkerId;
use ratatui::prelude::*;
use unicode_width::UnicodeWidthStr;

use crate::session::{NodeId, Round, SessionIdentity};
use crate::state::AppData;
use crate::ui::MID_DOT;
use crate::ui::markdown;
use crate::ui::wrap::wrap_and_tint;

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

pub struct ContextView {
    /// The worker to show. `None` shows the master agent.
    target: Option<WorkerId>,
    key: Option<PageKey>,
    lines: Vec<Line<'static>>,
    /// Increases each time that `lines` changes.
    version: u64,
}

impl ContextView {
    pub fn new(target: Option<WorkerId>) -> Self {
        Self {
            target,
            key: None,
            lines: Vec::new(),
            version: 0,
        }
    }

    /// Bring the rows up to date with `data`. Without a change, this costs one walk over
    /// the nodes of the checkpoint.
    pub fn sync(&mut self, data: &AppData, width: u16) {
        let (source, context) = latest(data, self.target.as_ref());
        let key = PageKey {
            session: data.session.identity(),
            source,
            has_context: context.is_some(),
            width,
        };
        if self.key.as_ref() == Some(&key) {
            return;
        }
        self.lines = page_lines(key.source.as_ref(), context, width.into());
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
}

/// The latest round of the agent, and its context.
fn latest<'a>(
    data: &'a AppData,
    target: Option<&WorkerId>,
) -> (Option<Source>, Option<&'a AgentContext>) {
    let streaming = &data.streaming;
    let live = streaming.is_streaming()
        && target.is_none_or(|worker| streaming.workers().any(|live| live.id == worker));
    if live {
        return (
            Some(Source::Live(streaming.generation)),
            streaming.context(target),
        );
    }
    let rounds: Vec<(&NodeId, &Round)> = data
        .session
        .active_checkpoint()
        .1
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

/// A head row, a header per template with its text as markdown, then the marker row.
fn page_lines(
    source: Option<&Source>,
    context: Option<&AgentContext>,
    width: usize,
) -> Vec<Line<'static>> {
    let wrap = |line: Line<'static>| wrap_and_tint(Text::from(line), width, Style::default());
    let mut lines = wrap(head_line(source, context));
    lines.push(Line::default());

    match (source, context) {
        (None, _) => lines.push(Line::styled("No rounds yet.", NOTE)),
        (Some(_), None) => lines.push(Line::styled(
            "No context recorded for this agent in this round.",
            NOTE,
        )),
        (Some(_), Some(context)) => {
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
        }
    }

    lines.push(Line::default());
    let rule = "━".repeat(width.saturating_sub(MARKER.width()));
    lines.push(Line::styled(format!("{MARKER}{rule}"), HEADER));
    lines.push(Line::default());
    lines
}

/// The round, then the persona, model and size of the context.
fn head_line(source: Option<&Source>, context: Option<&AgentContext>) -> Line<'static> {
    let mut spans = vec!["Context".magenta().bold()];
    let label = match source {
        None => return Line::from(spans),
        Some(Source::Node(_, n)) => format!("Round {n}"),
        Some(Source::Live(_)) => "Live round".to_string(),
    };
    spans.extend([MID_DOT.gray(), label.bold()]);
    if let Some(context) = context {
        let bytes = context.preamble.text.len()
            + context.docs.iter().map(|doc| doc.text.len()).sum::<usize>();
        spans.extend([
            MID_DOT.gray(),
            context.persona.clone().yellow(),
            MID_DOT.gray(),
            context.model_id.clone().cyan(),
            MID_DOT.gray(),
            format!("preamble + {} docs, {}", context.docs.len(), size(bytes)).gray(),
        ]);
    }
    Line::from(spans)
}

fn size(bytes: usize) -> String {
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

    #[test]
    fn the_docs_render_as_markdown_above_the_marker() {
        let data = app_data(session_with(&[Some("The **gate** opens.")]));
        let mut view = ContextView::new(None);
        view.sync(&data, 40);
        let rows = rows(&view);
        let at = |prefix: &str| rows.iter().position(|row| row.starts_with(prefix));
        assert!(at("━━ Preamble") < at("━━ Doc 1/1"), "{rows:?}");
        assert!(at("The gate opens.") < at(MARKER), "{rows:?}");
        let marker = &rows[at(MARKER).unwrap()];
        assert_eq!(marker.width(), 40);
    }

    #[test]
    fn only_the_latest_round_shows() {
        let data = app_data(session_with(&[Some("first gate"), Some("second gate")]));
        let mut view = ContextView::new(None);
        view.sync(&data, 80);
        let rows = rows(&view);
        assert!(rows[0].contains("Round 2"), "{rows:?}");
        assert!(rows.iter().any(|row| row == "second gate"));
        assert!(!rows.iter().any(|row| row == "first gate"));
    }

    #[test]
    fn a_latest_round_with_no_context_says_so() {
        let data = app_data(session_with(&[Some("a"), None]));
        let mut view = ContextView::new(None);
        view.sync(&data, 80);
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
        view.sync(&data, 80);
        let before = view.version();
        view.sync(&data, 80);
        assert_eq!(view.version(), before);

        for event in live_events() {
            feed(&mut data, None, event);
        }
        let event = StreamEvent::from(HarnessEvent::AgentContext {
            worker_id: None,
            context: context("Lore Master", "live gate"),
        });
        data.streaming.on_stream_event(event, &mut data.session);
        view.sync(&data, 80);
        assert_ne!(view.version(), before);
        let rows = rows(&view);
        assert!(rows[0].contains("Live round"), "{rows:?}");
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
        view.sync(&data, 80);
        let rows = rows(&view);
        assert!(rows[0].contains("Round 1"), "{rows:?}");
        assert!(rows.iter().any(|row| row == "scout gate"));
    }
}
