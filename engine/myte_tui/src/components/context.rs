//! The context view of a chat pane: the rendered preamble and context docs of an agent,
//! one round at a time.
//!
//! The docs render as markdown, the same way as the transcript. The page of each round is
//! one buffer for find, see [`crate::ui::find`]. The slot of a page is the index of its
//! round node in the checkpoint. The round in flight comes last.
//!
//! Committed rounds never change, so their pages are cached by node ID and width, as in
//! [`TranscriptView`](crate::components::transcript::TranscriptView). The round in flight
//! gets its context once, so its page is cached by streaming generation.

use std::collections::HashMap;
use std::sync::Arc;

use myte_dm::round::AgentContext;
use myte_dm::tools::WorkerId;
use ratatui::prelude::*;

use crate::action::Scroll;
use crate::session::{NodeId, Round, SessionIdentity};
use crate::state::{AppData, ScrollState};
use crate::ui::MID_DOT;
use crate::ui::find::{BufferId, Kind, Marks, draw_rows};
use crate::ui::markdown;
use crate::ui::wrap::wrap_and_tint;

const HEADER: Style = Style::new().fg(Color::Magenta).add_modifier(Modifier::BOLD);
const NOTE: Style = Style::new()
    .fg(Color::DarkGray)
    .add_modifier(Modifier::ITALIC);

/// The context of one agent in one round, rendered.
#[derive(Debug, PartialEq)]
struct Page {
    persona: String,
    model_id: String,
    docs: usize,
    bytes: usize,
    lines: Vec<Line<'static>>,
}

/// What the page of the round in flight was built from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct LiveKey {
    generation: u64,
    has_context: bool,
    width: u16,
}

/// The pages of the active checkpoint, for one width.
#[derive(Default)]
struct Layout {
    width: Option<u16>,
    nodes: Vec<NodeId>,
    /// The page of each round node. `None`: no context recorded.
    pages: Vec<Option<Arc<Page>>>,
}

/// The context view of one agent: the master agent, or one worker.
pub struct ContextView {
    /// The worker to show. `None` shows the master agent.
    target: Option<WorkerId>,
    scroll: ScrollState,
    /// The slot to show. `None` shows the last slot with a page.
    selected: Option<usize>,
    /// The session that `pages` belongs to. `None` before the first sync.
    session: Option<SessionIdentity>,
    pages: HashMap<(NodeId, u16), Option<Arc<Page>>>,
    layout: Layout,
    /// The round in flight. `None` while no round streams.
    live: Option<(LiveKey, Option<Arc<Page>>)>,
    layout_version: u64,
    live_version: u64,
    open: bool,
}

impl Default for ContextView {
    fn default() -> Self {
        Self::new(None)
    }
}

impl ContextView {
    pub fn new(target: Option<WorkerId>) -> Self {
        Self {
            target,
            scroll: ScrollState::pager(),
            selected: None,
            session: None,
            pages: HashMap::new(),
            layout: Layout::default(),
            live: None,
            layout_version: 0,
            live_version: 0,
            open: false,
        }
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn toggle(&mut self) {
        self.open = !self.open;
    }

    /// Close the view. Returns false when it was not open.
    pub fn close(&mut self) -> bool {
        std::mem::replace(&mut self.open, false)
    }

    pub fn on_scroll(&mut self, scroll: Scroll) {
        self.scroll.process(scroll);
    }

    /// Bring the pages up to date with `data`. Without a change, this costs one walk over
    /// the node IDs of the checkpoint.
    pub fn sync(&mut self, data: &AppData, width: u16) {
        if self.session != Some(data.session.identity()) {
            self.session = Some(data.session.identity());
            self.pages.clear();
            self.layout = Layout::default();
            self.layout_version += 1;
        }
        if self.layout.width.is_some_and(|old| old != width) {
            self.pages.retain(|(_, cached), _| *cached == width);
        }

        let rounds = data
            .session
            .active_checkpoint()
            .1
            .nodes()
            .iter()
            .filter_map(|node| node.round().map(|round| (node.id(), round)));
        let unchanged = self.layout.width == Some(width)
            && (self.layout.nodes.iter()).eq(rounds.clone().map(|(id, _)| id));
        if !unchanged {
            let mut layout = Layout {
                width: Some(width),
                ..Layout::default()
            };
            for (id, round) in rounds {
                let page = self
                    .pages
                    .entry((id.clone(), width))
                    .or_insert_with(|| {
                        context_of(round, self.target.as_ref())
                            .map(|context| Arc::new(Page::build(context, width.into())))
                    })
                    .clone();
                layout.nodes.push(id.clone());
                layout.pages.push(page);
            }
            self.layout = layout;
            self.layout_version += 1;
        }

        let streaming = &data.streaming;
        let context = streaming
            .is_streaming()
            .then(|| streaming.context(self.target.as_ref()))
            .flatten();
        let key = streaming.is_streaming().then_some(LiveKey {
            generation: streaming.generation,
            has_context: context.is_some(),
            width,
        });
        if key != self.live.as_ref().map(|(key, _)| *key) {
            self.live = key.map(|key| {
                let page = context.map(|context| Arc::new(Page::build(context, width.into())));
                (key, page)
            });
            self.live_version += 1;
        }
    }

    /// The round node IDs of the checkpoint, as of the last sync.
    #[cfg(test)]
    fn nodes(&self) -> &[NodeId] {
        &self.layout.nodes
    }

    /// The slot of the round in flight.
    pub fn live_slot(&self) -> usize {
        self.layout.nodes.len()
    }

    /// Change counters: the first for the committed rounds, the second for the round in flight.
    pub fn versions(&self) -> (u64, u64) {
        (self.layout_version, self.live_version)
    }

    fn slot_count(&self) -> usize {
        self.layout.nodes.len() + self.live.is_some() as usize
    }

    fn page(&self, slot: usize) -> Option<&Arc<Page>> {
        match self.layout.pages.get(slot) {
            Some(page) => page.as_ref(),
            None if slot == self.live_slot() => self.live.as_ref()?.1.as_ref(),
            None => None,
        }
    }

    /// The slot on screen: the selected slot, else the last slot with a page.
    fn shown(&self) -> Option<usize> {
        let count = self.slot_count();
        self.selected
            .filter(|&slot| slot < count)
            .or_else(|| (0..count).rev().find(|&slot| self.page(slot).is_some()))
    }

    /// Each row of each page, as `(slot, row, line)`.
    pub fn located_rows(&self) -> impl Iterator<Item = (usize, usize, &Line<'static>)> {
        (0..self.slot_count())
            .filter_map(|slot| Some((slot, self.page(slot)?)))
            .flat_map(|(slot, page)| {
                (page.lines.iter().enumerate()).map(move |(row, line)| (slot, row, line))
            })
    }

    /// Show the page of `slot`. A new page shows from its top.
    pub fn select(&mut self, slot: usize) {
        if self.shown() != Some(slot) {
            self.scroll.top();
        }
        self.selected = Some(slot);
    }

    /// The `(slot, row)` at the top of the view. `None` with no page on screen.
    pub fn position(&self) -> Option<(usize, usize)> {
        let slot = self.shown()?;
        self.page(slot)?;
        Some((slot, self.scroll.offset))
    }

    /// Show the page of `slot`, scrolled so that `row` shows. A row out of view moves to a
    /// third of `height`.
    pub fn scroll_to(&mut self, slot: usize, row: usize, height: usize) {
        self.select(slot);
        if row < self.scroll.offset || row >= self.scroll.offset + height {
            self.scroll.offset = row.saturating_sub(height / 3);
            self.scroll.sticky = false;
        }
    }

    /// Draw the head line and the page on screen, with `marks`. Call
    /// [`ContextView::sync`] first.
    pub fn draw(&mut self, frame: &mut Frame, area: Rect, marks: Marks, focused: bool) {
        let [head_area, body_area] =
            ratatui::layout::Layout::vertical([Constraint::Length(1), Constraint::Fill(1)])
                .areas(area);
        let slot = self.shown();
        let page = slot.and_then(|slot| self.page(slot)).cloned();

        let label = match slot {
            None => None,
            Some(slot) if slot == self.live_slot() => Some("Live round".to_string()),
            Some(slot) => Some(format!("Round {}/{}", slot + 1, self.layout.nodes.len())),
        };
        frame.render_widget(head_line(label, page.as_deref(), focused), head_area);

        let Some(page) = page else {
            self.scroll.readjust(body_area.height, 1);
            let note = match slot {
                None => "No context recorded for this agent yet.",
                Some(_) => "No context recorded for this agent in this round.",
            };
            frame.render_widget(Line::styled(note, NOTE), body_area);
            return;
        };
        self.scroll.readjust(body_area.height, page.lines.len());
        let slot = slot.expect("a page has a slot");
        let buffer = BufferId {
            slot,
            kind: Kind::Context,
        };
        let rows = (page.lines.iter().enumerate())
            .skip(self.scroll.offset)
            .map(|(row, line)| marks.apply(buffer, row, line));
        draw_rows(frame, body_area, rows);
    }

    pub fn render(&mut self, frame: &mut Frame, area: Rect, data: &AppData, focused: bool) {
        self.sync(data, area.width);
        self.draw(frame, area, Marks::default(), focused);
    }
}

fn context_of<'a>(round: &'a Round, target: Option<&WorkerId>) -> Option<&'a AgentContext> {
    match target {
        None => round.transcript.context.as_ref(),
        Some(worker) => round.transcript.workers.get(worker)?.context.as_ref(),
    }
}

/// The round, then the persona, model and size of the context.
fn head_line(label: Option<String>, page: Option<&Page>, focused: bool) -> Line<'static> {
    let title = if focused {
        "Context".magenta().bold()
    } else {
        "Context".gray().bold()
    };
    let mut spans = vec![title];
    let Some(label) = label else {
        return Line::from(spans);
    };
    spans.extend([MID_DOT.gray(), label.bold()]);
    if let Some(page) = page {
        spans.extend([
            MID_DOT.gray(),
            page.persona.clone().yellow(),
            MID_DOT.gray(),
            page.model_id.clone().cyan(),
            MID_DOT.gray(),
            format!("preamble + {} docs, {}", page.docs, size(page.bytes)).gray(),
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

impl Page {
    /// A header per template, then its text as markdown.
    fn build(context: &AgentContext, width: usize) -> Self {
        let count = context.docs.len();
        let docs = std::iter::once(("Preamble".to_string(), &context.preamble)).chain(
            (context.docs.iter().enumerate())
                .map(|(i, doc)| (format!("Doc {}/{count}", i + 1), doc)),
        );
        let mut lines = Vec::new();
        for (n, (label, doc)) in docs.enumerate() {
            if n > 0 {
                lines.push(Line::default());
            }
            let header = format!("━━ {label} · {} · {}", doc.template, size(doc.text.len()));
            lines.extend(wrap_and_tint(
                Text::from(Line::styled(header, HEADER)),
                width,
                Style::default(),
            ));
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
        Self {
            persona: context.persona.clone(),
            model_id: context.model_id.clone(),
            docs: count,
            bytes: context.preamble.text.len()
                + context.docs.iter().map(|doc| doc.text.len()).sum::<usize>(),
            lines,
        }
    }
}

#[cfg(test)]
mod tests {
    use myte_dm::event::{HarnessEvent, StreamEvent};

    use super::*;
    use crate::components::transcript::tests::{feed, live_events};
    use crate::session::Session;
    use crate::session::checkpoint::tests::completed;
    use crate::state::streaming::tests::context;
    use crate::testing::{app_data, draw, text};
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

    fn screen(view: &mut ContextView, data: &AppData) -> String {
        text(&draw(80, 12, |frame| {
            view.render(frame, frame.area(), data, true)
        }))
    }

    #[test]
    fn the_docs_render_as_markdown() {
        let data = app_data(session_with(&[Some("The **gate** opens.")]));
        let mut view = ContextView::new(None);
        view.sync(&data, 80);
        let rows: Vec<String> = view
            .located_rows()
            .map(|(.., line)| row_text(line))
            .collect();
        assert!(rows.iter().any(|row| row == "The gate opens."), "{rows:?}");
        assert!(
            rows.iter().any(|row| row.starts_with("━━ Doc 1/1")),
            "{rows:?}"
        );
    }

    #[test]
    fn the_view_shows_the_last_page_until_a_slot_is_selected() {
        let data = app_data(session_with(&[Some("first gate"), Some("second gate")]));
        let mut view = ContextView::new(None);
        let screen_now = screen(&mut view, &data);
        assert!(screen_now.contains("Round 2/2"), "{screen_now}");
        assert!(screen_now.contains("second gate"), "{screen_now}");

        view.select(0);
        let screen_now = screen(&mut view, &data);
        assert!(screen_now.contains("Round 1/2"), "{screen_now}");
        assert!(screen_now.contains("first gate"), "{screen_now}");
    }

    #[test]
    fn located_rows_skip_rounds_with_no_context() {
        let data = app_data(session_with(&[Some("a"), None, Some("c")]));
        let mut view = ContextView::new(None);
        view.sync(&data, 80);
        assert_eq!(view.nodes().len(), 3);
        let mut slots: Vec<usize> = view.located_rows().map(|(slot, ..)| slot).collect();
        slots.dedup();
        assert_eq!(slots, [0, 2]);

        view.select(1);
        let screen_now = screen(&mut view, &data);
        assert!(screen_now.contains("No context recorded"), "{screen_now}");
    }

    #[test]
    fn the_round_in_flight_gets_the_last_slot() {
        let mut data = app_data(session_with(&[Some("a")]));
        let mut view = ContextView::new(None);
        view.sync(&data, 80);
        let before = view.versions();
        for event in live_events() {
            feed(&mut data, None, event);
        }
        let event = StreamEvent::from(HarnessEvent::AgentContext {
            worker_id: None,
            context: context("Lore Master", "live gate"),
        });
        data.streaming.on_stream_event(event, &mut data.session);
        view.sync(&data, 80);
        assert_eq!(view.versions().0, before.0);
        assert_ne!(view.versions().1, before.1);
        assert!(
            view.located_rows().any(|(slot, _, line)| {
                slot == view.live_slot() && row_text(line) == "live gate"
            })
        );
        assert!(screen(&mut view, &data).contains("Live round"));
    }
}
