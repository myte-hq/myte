//! Find in a chat pane: one search over the transcript and the agent context, vim style.
//!
//! Ctrl+F splits the pane: the context view on top, the transcript below, and the find bar
//! in place of the prompt. The search runs on the rows that both views draw, see
//! [`crate::ui::find`]. Hits form one jumplist in buffer order, and a jump shows the round
//! and the view of its hit.
//!
//! A hit names its round by slot. When the round nodes of the checkpoint change, the hits
//! reset, so a slot always means the same round.

use myte_dm::tools::WorkerId;
use ratatui::prelude::*;
use ratatui::widgets::{Block, Borders, Paragraph};
use unicode_width::UnicodeWidthStr;

use crate::action::{Action, Edit, Focus, Select};
use crate::components::context::ContextView;
use crate::components::transcript::TranscriptView;
use crate::session::{NodeId, SessionIdentity};
use crate::state::{AppData, Effect, TextInputState};
use crate::ui::find::{BufferId, Hit, Kind, Loc, Marks, Needle};

const FIND_LABEL: &str = "Find: ";

/// The split view of a chat pane while find is open.
pub struct FindView {
    context: ContextView,
    /// `Some` while find is open.
    finder: Option<Finder>,
    /// The view that takes the scroll keys.
    focus: Kind,
    /// The context page follows the round at the top of the transcript. A jump stops this,
    /// a scroll of the transcript starts it again.
    follow: bool,
}

/// What the next render does to the current hit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Jump {
    Stay,
    /// Go to the first hit at or after the current hit, else at or after the view.
    Search,
    /// Go to the next hit, or to the previous one.
    Step {
        forward: bool,
    },
}

/// The inputs of a scan: the query, and the change counters of both views as
/// `[transcript, context]`.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ScanKey {
    query: String,
    committed: [u64; 2],
    live: [u64; 2],
}

/// The query and its jumplist.
struct Finder {
    query: TextInputState,
    /// All hits, sorted by place.
    hits: Vec<Hit>,
    /// The place of the current hit. It stays when the hits change.
    cursor: Option<Loc>,
    /// `false` after a scroll by hand: the next jump starts from the view, not the cursor.
    anchored: bool,
    jump: Jump,
    corpus: Option<(SessionIdentity, Vec<NodeId>)>,
    scanned: Option<ScanKey>,
}

impl FindView {
    pub fn new(target: Option<WorkerId>) -> Self {
        Self {
            context: ContextView::new(target),
            finder: None,
            focus: Kind::Transcript,
            follow: true,
        }
    }

    pub fn is_open(&self) -> bool {
        self.finder.is_some()
    }

    pub fn toggle(&mut self) {
        if !self.close() {
            self.finder = Some(Finder::new());
            self.focus = Kind::Transcript;
            self.follow = true;
        }
    }

    /// Close find. Returns false when it was not open.
    pub fn close(&mut self) -> bool {
        self.finder.take().is_some()
    }

    pub fn on_action(&mut self, action: Action, transcript: &mut TranscriptView) -> Option<Effect> {
        let finder = self.finder.as_mut()?;
        match action {
            Action::Edit(Edit::Type('\n') | Edit::Copy) => {}
            Action::Edit(Edit::Paste(text)) => {
                finder
                    .query
                    .paste(text.lines().next().unwrap_or_default().to_string());
                finder.jump = Jump::Search;
            }
            Action::Edit(edit) => {
                finder.query.process(edit);
                finder.jump = Jump::Search;
            }
            Action::Submit | Action::Select(Select::Down | Select::Next) => {
                finder.jump = Jump::Step { forward: true }
            }
            Action::Select(Select::Up | Select::Prev) => {
                finder.jump = Jump::Step { forward: false }
            }
            Action::Focus(Focus::Next | Focus::Prev) => self.focus = self.focus.other(),
            Action::Scroll(scroll) => {
                finder.anchored = false;
                match self.focus {
                    Kind::Transcript => {
                        transcript.on_scroll(scroll);
                        self.follow = true;
                    }
                    Kind::Context => self.context.on_scroll(scroll),
                }
            }
            Action::Select(Select::Left | Select::Right)
            | Action::SubmitNew
            | Action::Global(_) => {}
        }
        None
    }

    pub fn render(
        &mut self,
        frame: &mut Frame,
        area: Rect,
        data: &AppData,
        transcript: &mut TranscriptView,
        focused: bool,
    ) {
        let Some(finder) = self.finder.as_mut() else {
            return;
        };
        let [context_area, split_area, transcript_area, find_area] = Layout::vertical([
            Constraint::Fill(2),
            Constraint::Length(1),
            Constraint::Fill(3),
            Constraint::Length(2),
        ])
        .areas(area);

        transcript.sync(data, transcript_area.width);
        self.context.sync(data, context_area.width);
        debug_assert_eq!(transcript.live_slot(), self.context.live_slot());

        if finder.on_corpus(data.session.identity(), transcript.nodes()) {
            transcript.scroll_to_bottom();
            self.follow = true;
        }
        finder.scan(transcript, &self.context);

        let position = match self.focus {
            Kind::Transcript => transcript.position(),
            Kind::Context => self.context.position(),
        }
        .map(|(slot, row)| Loc {
            buffer: BufferId {
                slot,
                kind: self.focus,
            },
            row,
            byte: 0,
        });
        if let Some(hit) = finder.take_jump(position) {
            let BufferId { slot, kind } = hit.buffer;
            let context_height = context_area.height.saturating_sub(1).into();
            let transcript_height = transcript_area.height.into();
            match kind {
                Kind::Transcript => {
                    transcript.scroll_to(slot, hit.row, transcript_height);
                    self.context.select(slot);
                }
                Kind::Context => {
                    self.context.scroll_to(slot, hit.row, context_height);
                    transcript.scroll_to(slot, 0, transcript_height);
                }
            }
            self.focus = kind;
            self.follow = false;
        }

        let marks = finder.marks();
        transcript.draw(frame, transcript_area, marks);
        if self.follow
            && let Some((slot, _)) = transcript.position()
        {
            self.context.select(slot);
        }
        self.context
            .draw(frame, context_area, marks, self.focus == Kind::Context);

        let title = if self.focus == Kind::Transcript {
            " Transcript ".magenta().bold()
        } else {
            " Transcript ".gray().bold()
        };
        frame.render_widget(
            Block::new()
                .borders(Borders::TOP)
                .border_style(Style::new().fg(Color::DarkGray))
                .title(title),
            split_area,
        );

        finder.draw_bar(frame, find_area, focused);
    }
}

impl Finder {
    fn new() -> Self {
        Self {
            query: TextInputState::new(),
            hits: Vec::new(),
            cursor: None,
            anchored: true,
            jump: Jump::Stay,
            corpus: None,
            scanned: None,
        }
    }

    /// Note the round nodes that the views show. When they change, clear the hits and
    /// keep the query, then return true.
    fn on_corpus(&mut self, session: SessionIdentity, nodes: &[NodeId]) -> bool {
        let same = self
            .corpus
            .as_ref()
            .is_some_and(|(old, ids)| *old == session && ids.as_slice() == nodes);
        if same {
            return false;
        }
        let first = self.corpus.is_none();
        self.corpus = Some((session, nodes.to_vec()));
        if first {
            return false;
        }
        self.hits.clear();
        self.cursor = None;
        self.anchored = true;
        self.jump = Jump::Stay;
        self.scanned = None;
        true
    }

    /// Find the hits again when the query or a view changed. A change in the round in
    /// flight only scans that round again.
    fn scan(&mut self, transcript: &TranscriptView, context: &ContextView) {
        let (transcript_committed, transcript_live) = transcript.versions();
        let (context_committed, context_live) = context.versions();
        let key = ScanKey {
            query: self.query.text.clone(),
            committed: [transcript_committed, context_committed],
            live: [transcript_live, context_live],
        };
        if self.scanned.as_ref() == Some(&key) {
            return;
        }
        let full = self
            .scanned
            .as_ref()
            .is_none_or(|old| old.query != key.query || old.committed != key.committed);
        self.scanned = Some(key);

        let Some(needle) = Needle::new(&self.query.text) else {
            self.hits.clear();
            return;
        };
        let from = if full { 0 } else { transcript.live_slot() };
        let kept = self.hits.partition_point(|hit| hit.buffer.slot < from);
        self.hits.truncate(kept);

        let in_scope = |(slot, ..): &(usize, usize, _)| *slot >= from;
        let mut found = needle.hits(Kind::Context, context.located_rows().filter(in_scope));
        found.extend(needle.hits(Kind::Transcript, transcript.located_rows().filter(in_scope)));
        found.sort_by_key(Hit::loc);
        self.hits.extend(found);

        if let Some(cursor) = self.cursor
            && let Some(hit) = self.hits.get(self.at_or_after(cursor))
        {
            self.cursor = Some(hit.loc());
        }
    }

    /// The index of the first hit at or after `loc`. The length when none is.
    fn at_or_after(&self, loc: Loc) -> usize {
        self.hits.partition_point(|hit| hit.loc() < loc)
    }

    fn current(&self) -> Option<usize> {
        let cursor = self.cursor?;
        self.hits.binary_search_by_key(&cursor, Hit::loc).ok()
    }

    /// Do the pending jump from the cursor, or from `position` at the top of the focused
    /// view. Returns the new current hit.
    fn take_jump(&mut self, position: Option<Loc>) -> Option<Hit> {
        let jump = std::mem::replace(&mut self.jump, Jump::Stay);
        let count = self.hits.len();
        if count == 0 {
            return None;
        }
        let start = Loc {
            buffer: BufferId {
                slot: 0,
                kind: Kind::Context,
            },
            row: 0,
            byte: 0,
        };
        let anchor = self.cursor.filter(|_| self.anchored);
        let index = match jump {
            Jump::Stay => return None,
            Jump::Search => {
                let from = anchor.or(position).unwrap_or(start);
                self.at_or_after(from) % count
            }
            Jump::Step { forward } => match self.current().filter(|_| self.anchored) {
                Some(at) if forward => (at + 1) % count,
                Some(at) => (at + count - 1) % count,
                None => {
                    let at = self.at_or_after(position.unwrap_or(start));
                    if forward {
                        at % count
                    } else {
                        (at + count - 1) % count
                    }
                }
            },
        };
        let hit = self.hits[index].clone();
        self.cursor = Some(hit.loc());
        self.anchored = true;
        Some(hit)
    }

    fn marks(&self) -> Marks<'_> {
        Marks::new(&self.hits, self.current())
    }

    /// `Find: <query>`, then the place of the current hit in the jumplist.
    fn draw_bar(&self, frame: &mut Frame, area: Rect, focused: bool) {
        let block = Block::new()
            .borders(Borders::TOP)
            .border_style(Style::new().fg(if focused { Color::Magenta } else { Color::Gray }));
        let inner = block.inner(area);
        frame.render_widget(block, area);

        let query = &self.query.text;
        let count = if query.is_empty() {
            "Type to search".dark_gray().italic()
        } else if self.hits.is_empty() {
            "No matches".red()
        } else if let Some(at) = self.current() {
            format!("[{}/{}]", at + 1, self.hits.len()).yellow()
        } else {
            format!("[{} matches]", self.hits.len()).yellow()
        };
        frame.render_widget(
            Paragraph::new(Line::from(count)).alignment(Alignment::Right),
            inner,
        );
        frame.render_widget(
            Paragraph::new(Line::from(vec![
                FIND_LABEL.magenta().bold(),
                query.clone().into(),
            ])),
            inner,
        );
        if focused {
            let x = inner.x + (FIND_LABEL.width() + query.width()) as u16;
            frame.set_cursor_position((x.min(inner.right().saturating_sub(1)), inner.y));
        }
    }
}

#[cfg(test)]
mod tests {
    use myte_dm::event::{HarnessEvent, StreamEvent};
    use myte_dm::session::{Awaiting, RoundEnd};

    use super::*;
    use crate::components::transcript::tests::{feed, live_events, round};
    use crate::session::Session;
    use crate::state::streaming::tests::{context, output};
    use crate::testing::{app_data, draw, text};

    struct Pane {
        find: FindView,
        transcript: TranscriptView,
    }

    impl Pane {
        fn open(target: Option<WorkerId>) -> Self {
            let mut find = FindView::new(target.clone());
            find.toggle();
            Self {
                find,
                transcript: TranscriptView::new(target),
            }
        }

        fn act(&mut self, action: Action) {
            self.find.on_action(action, &mut self.transcript);
        }

        fn search(&mut self, query: &str) {
            for c in query.chars() {
                self.act(Action::Edit(Edit::Type(c)));
            }
        }

        fn render(&mut self, data: &AppData) -> String {
            text(&draw(80, 30, |frame| {
                self.find
                    .render(frame, frame.area(), data, &mut self.transcript, true)
            }))
        }

        fn finder(&self) -> &Finder {
            self.find.finder.as_ref().unwrap()
        }

        fn current(&self) -> Option<Hit> {
            let finder = self.finder();
            finder.current().map(|at| finder.hits[at].clone())
        }
    }

    /// Rounds with a context each. Each round names `gate` in its context and its chat.
    fn data(rounds: usize) -> AppData {
        let mut session = Session::default();
        for n in 0..rounds {
            let mut round = round(n, None);
            round.transcript.context = Some(context("Lore Master", &format!("Context {n}: gate")));
            session.append_round(round);
        }
        app_data(session)
    }

    #[test]
    fn steps_go_context_then_transcript_by_round_and_wrap() {
        let data = data(2);
        let mut pane = Pane::open(None);
        pane.render(&data);
        pane.search("gate");
        pane.render(&data);

        let hits = pane.finder().hits.clone();
        let kinds: Vec<(usize, Kind)> = hits
            .iter()
            .map(|hit| (hit.buffer.slot, hit.buffer.kind))
            .collect();
        let mut sorted = kinds.clone();
        sorted.sort();
        assert_eq!(kinds, sorted);
        assert_eq!(kinds.first(), Some(&(0, Kind::Context)));
        assert!(kinds.contains(&(0, Kind::Transcript)));
        assert_eq!(kinds.last().map(|(slot, _)| *slot), Some(1));

        let first = pane.current().unwrap();
        for _ in 0..hits.len() {
            pane.act(Action::Select(Select::Next));
            pane.render(&data);
        }
        assert_eq!(pane.current(), Some(first.clone()));
        let at = hits.iter().position(|hit| *hit == first).unwrap();
        for back in 1..=hits.len() {
            pane.act(Action::Select(Select::Prev));
            pane.render(&data);
            let wanted = &hits[(at + hits.len() - back) % hits.len()];
            assert_eq!(pane.current().as_ref(), Some(wanted));
        }
    }

    #[test]
    fn a_search_starts_at_the_top_of_the_focused_view() {
        let data = data(3);
        let mut pane = Pane::open(None);
        pane.render(&data);
        let position = pane.transcript.position().unwrap();
        assert!(position.0 > 0, "the transcript sticks to the bottom");

        pane.search("gate");
        let screen = pane.render(&data);
        let hit = pane.current().unwrap();
        assert_eq!(hit.buffer.kind, Kind::Transcript);
        assert!(
            (hit.buffer.slot, hit.row) >= position,
            "{hit:?} {position:?}"
        );
        assert!(screen.contains("Round 3/3"), "{screen}");
    }

    #[test]
    fn a_jump_to_a_context_hit_shows_its_page() {
        let data = data(3);
        let mut pane = Pane::open(None);
        pane.render(&data);
        pane.search("Context 0");
        let screen = pane.render(&data);
        let hit = pane.current().unwrap();
        assert_eq!((hit.buffer.slot, hit.buffer.kind), (0, Kind::Context));
        assert!(screen.contains("Round 1/3"), "{screen}");
        assert!(screen.contains("[1/1]"), "{screen}");
        assert_eq!(pane.find.focus, Kind::Context);
    }

    #[test]
    fn a_scroll_by_hand_moves_the_start_of_the_next_jump() {
        let data = data(3);
        let mut pane = Pane::open(None);
        pane.render(&data);
        pane.search("gate");
        pane.render(&data);
        pane.act(Action::Scroll(crate::action::Scroll::Top));
        pane.render(&data);
        pane.act(Action::Select(Select::Next));
        pane.render(&data);
        let hit = pane.current().unwrap();
        assert_eq!((hit.buffer.slot, hit.buffer.kind), (0, Kind::Transcript));
    }

    #[test]
    fn a_new_round_clears_the_hits_and_keeps_the_query() {
        let mut data = data(1);
        let mut pane = Pane::open(None);
        pane.render(&data);
        pane.search("road");
        pane.render(&data);
        let committed = pane.finder().hits.len();
        assert!(committed > 0);

        for event in live_events() {
            feed(&mut data, None, event);
        }
        let event = StreamEvent::from(HarnessEvent::AgentContext {
            worker_id: None,
            context: context("Lore Master", "live road"),
        });
        data.streaming.on_stream_event(event, &mut data.session);
        pane.render(&data);
        let live = pane.finder().hits.len();
        assert!(live > committed, "the round in flight adds hits");

        let end = StreamEvent::End {
            output: output(RoundEnd::Completed { op: None }, Awaiting::Message),
        };
        data.streaming.on_stream_event(end, &mut data.session);
        let screen = pane.render(&data);
        assert_eq!(pane.finder().query.text, "road");
        assert!(pane.finder().cursor.is_none());
        assert!(screen.contains("matches]"), "{screen}");
        assert!(pane.transcript.position().is_some());
    }

    #[test]
    fn a_worker_pane_finds_only_its_agent() {
        let worker = WorkerId::new();
        let mut session = Session::default();
        let mut first = round(0, Some(&worker));
        first.transcript.context = Some(context("Lore Master", "master gate"));
        first.transcript.workers[&worker].context = Some(context("Scout", "scout gate"));
        session.append_round(first);
        let data = app_data(session);

        let mut pane = Pane::open(Some(worker));
        pane.render(&data);
        pane.search("gate");
        let screen = pane.render(&data);
        assert!(screen.contains("Scout"), "{screen}");
        let rows: Vec<String> = pane
            .find
            .context
            .located_rows()
            .map(|(.., line)| crate::ui::find::row_text(line))
            .collect();
        assert!(rows.iter().any(|row| row == "scout gate"));
        assert!(!rows.iter().any(|row| row == "master gate"));
        assert!(pane.finder().hits.iter().all(|hit| hit.buffer.slot == 0));
    }
}
