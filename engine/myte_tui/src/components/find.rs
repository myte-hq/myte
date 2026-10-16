//! Find in a chat pane: one search over what the agent gets, vim style.
//!
//! Ctrl+F shows the agent context of the latest round, a marker row, then the messages of
//! all rounds, in one pane, with the find bar in place of the prompt. This is the order in
//! which the agent gets them. A pinned head line compares the size of the context with the
//! size of the messages. The search runs on the drawn rows, see [`crate::ui::find`],
//! and the hits form one jumplist in the order on screen.
//!
//! A hit names its round by slot. When the round nodes of the checkpoint change, the hits
//! reset and the view goes to the bottom, so a slot always means the same round.

use std::borrow::Cow;

use myte_dm::tools::WorkerId;
use ratatui::prelude::*;
use ratatui::widgets::{Block, Borders, Paragraph};
use unicode_width::UnicodeWidthStr;

use crate::action::{Action, Edit, Select};
use crate::components::context::ContextView;
use crate::components::transcript::TranscriptView;
use crate::session::transcript::message_bytes;
use crate::session::{CheckpointId, NodeId, SessionIdentity};
use crate::state::{AppData, Effect, ScrollState, TextInputState};
use crate::ui::find::{BufferId, Hit, Loc, Marks, Needle, draw_rows};
use crate::ui::{COLUMN_WIDTH, column};

const FIND_LABEL: &str = "Find: ";

pub struct FindView {
    /// The worker to show. `None` shows the master agent.
    target: Option<WorkerId>,
    context: ContextView,
    history: Option<History>,
    /// `Some` while find is open.
    finder: Option<Finder>,
    /// The scroll of the rows of find. `None` until the first render after find opens.
    scroll: Option<ScrollState>,
}

/// The bytes of the messages, with the session and the transcript versions at the count.
struct History {
    at: (SessionIdentity, (u64, u64)),
    bytes: usize,
}

/// The rows of find: the context rows, then the transcript rows.
struct Rows<'a> {
    head: &'a [Line<'static>],
    transcript: &'a TranscriptView,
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

/// The inputs of a scan: the query, and the change counters of the views.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ScanKey {
    query: String,
    context: u64,
    committed: u64,
    live: u64,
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
            context: ContextView::new(target.clone()),
            target,
            history: None,
            finder: None,
            scroll: None,
        }
    }

    pub fn is_open(&self) -> bool {
        self.finder.is_some()
    }

    pub fn toggle(&mut self) {
        if !self.close() {
            self.finder = Some(Finder::new());
            self.scroll = None;
        }
    }

    /// Close find. Returns false when it was not open.
    pub fn close(&mut self) -> bool {
        self.finder.take().is_some()
    }

    pub fn on_action(&mut self, action: Action) -> Option<Effect> {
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
            Action::Scroll(scroll) => {
                if let Some(state) = &mut self.scroll {
                    state.process(scroll);
                    finder.anchored = false;
                }
            }
            Action::Select(Select::Left | Select::Right)
            | Action::SubmitNew
            | Action::Delete
            | Action::Global(_) => {}
        }
        None
    }

    /// Draw find. The transcript keeps its own scroll for when find closes.
    pub fn render(
        &mut self,
        frame: &mut Frame,
        area: Rect,
        data: &AppData,
        anchor: &CheckpointId,
        transcript: &mut TranscriptView,
        focused: bool,
    ) {
        let Self {
            target,
            context,
            history,
            finder: Some(finder),
            scroll,
        } = self
        else {
            return;
        };
        let [head, _, body, bar] = Layout::vertical([
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Fill(1),
            Constraint::Length(2),
        ])
        .areas(area);
        let head = column(head, COLUMN_WIDTH);
        let body = column(body, COLUMN_WIDTH);

        transcript.sync(data, anchor, body.width);
        context.sync(data, anchor, body.width);

        let at = (data.session.identity(), transcript.versions());
        let bytes = match history {
            Some(history) if history.at == at => history.bytes,
            _ => {
                let bytes = history_bytes(data, anchor, target.as_ref());
                *history = Some(History { at, bytes });
                bytes
            }
        };
        frame.render_widget(context.head_line(bytes), head);

        let rows = Rows {
            head: context.lines(),
            transcript,
        };
        let scroll = scroll.get_or_insert_with(|| {
            let mut scroll = transcript.scroll().clone();
            scroll.offset = scroll.offset.saturating_add(rows.head.len());
            scroll
        });
        if finder.on_corpus(data.session.identity(), transcript.nodes()) {
            scroll.bottom();
        }
        finder.scan(&rows, context.version());

        let height = usize::from(body.height);
        scroll.readjust(body.height, rows.height());
        let position = rows.position(scroll.offset);
        if let Some(hit) = finder.take_jump(position)
            && let Some(at) = rows.row_of(hit.buffer, hit.row)
            && (at < scroll.offset || at >= scroll.offset + height)
        {
            scroll.offset = at.saturating_sub(height / 3);
            scroll.sticky = false;
            scroll.readjust(body.height, rows.height());
        }

        let marks = finder.marks();
        let drawn = rows.from(scroll.offset).map(|(at, line)| match at {
            Some((buffer, row)) => marks.apply(buffer, row, line),
            None => Cow::Borrowed(line),
        });
        draw_rows(frame, body, drawn);

        finder.draw_bar(frame, bar, focused);
    }
}

/// The bytes of the messages of the agent in the anchor checkpoint, the round in flight
/// included when the anchor is the cursor. See [`message_bytes`].
fn history_bytes(data: &AppData, anchor: &CheckpointId, target: Option<&WorkerId>) -> usize {
    let committed = (data.session.tree.get(anchor))
        .map(|checkpoint| checkpoint.chat(target))
        .unwrap_or_default();
    let live = match data.session.cursor == *anchor {
        true => data.streaming.active_chat(target),
        false => &[],
    };
    committed.into_iter().chain(live).map(message_bytes).sum()
}

impl Rows<'_> {
    fn height(&self) -> usize {
        self.head.len() + self.transcript.height()
    }

    /// The rows from `offset` on, with the buffer and row of each. A separator between two
    /// parts of the transcript has none.
    fn from(&self, offset: usize) -> impl Iterator<Item = (Option<(BufferId, usize)>, &Line<'_>)> {
        let head = (self.head.iter().enumerate())
            .skip(offset)
            .map(|(row, line)| (Some((BufferId::Context, row)), line));
        let tail = self
            .transcript
            .rows(offset.saturating_sub(self.head.len()))
            .map(|(at, line)| {
                (
                    at.map(|(slot, row)| (BufferId::Transcript(slot), row)),
                    line,
                )
            });
        head.chain(tail)
    }

    /// The place of the top row of the view at `offset`.
    fn position(&self, offset: usize) -> Option<Loc> {
        let (buffer, row) = self.from(offset).find_map(|(at, _)| at)?;
        Some(Loc {
            buffer,
            row,
            byte: 0,
        })
    }

    fn row_of(&self, buffer: BufferId, row: usize) -> Option<usize> {
        match buffer {
            BufferId::Context => Some(row),
            BufferId::Transcript(slot) => {
                Some(self.head.len() + self.transcript.start_of(slot)? + row)
            }
        }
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

    /// Find the hits again where the query or the rows changed: the context, the committed
    /// rounds, the round in flight. A part with no change keeps its hits.
    fn scan(&mut self, rows: &Rows, context_version: u64) {
        let (committed, live) = rows.transcript.versions();
        let key = ScanKey {
            query: self.query.text.clone(),
            context: context_version,
            committed,
            live,
        };
        if self.scanned.as_ref() == Some(&key) {
            return;
        }
        let old = self.scanned.replace(key.clone());
        let Some(needle) = Needle::new(&key.query) else {
            self.hits.clear();
            return;
        };
        let full = old
            .as_ref()
            .is_none_or(|old| old.query != key.query || old.committed != key.committed);
        let changed =
            |part: fn(&ScanKey) -> u64| full || old.as_ref().map(part) != Some(part(&key));

        let live_slot = rows.transcript.live_slot();
        let live_buffer = BufferId::Transcript(live_slot);
        let context_end = self
            .hits
            .partition_point(|hit| hit.buffer == BufferId::Context);
        let live_start = self.hits.partition_point(|hit| hit.buffer < live_buffer);
        let transcript = |live: bool| {
            (rows.transcript.located_rows())
                .filter(move |(slot, ..)| (*slot >= live_slot) == live)
                .map(|(slot, row, line)| (BufferId::Transcript(slot), row, line))
        };

        let mut hits = if changed(|key| key.context) {
            let head =
                (rows.head.iter().enumerate()).map(|(row, line)| (BufferId::Context, row, line));
            needle.hits(head)
        } else {
            self.hits[..context_end].to_vec()
        };
        if full {
            hits.extend(needle.hits(transcript(false)));
        } else {
            hits.extend_from_slice(&self.hits[context_end..live_start]);
        }
        if changed(|key| key.live) {
            hits.extend(needle.hits(transcript(true)));
        } else {
            hits.extend_from_slice(&self.hits[live_start..]);
        }
        debug_assert!(hits.is_sorted_by_key(Hit::loc));
        self.hits = hits;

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

    /// Do the pending jump from the cursor, or from `position` at the top of the view.
    /// Returns the new current hit.
    fn take_jump(&mut self, position: Option<Loc>) -> Option<Hit> {
        let jump = std::mem::replace(&mut self.jump, Jump::Stay);
        let count = self.hits.len();
        if count == 0 {
            return None;
        }
        let start = Loc {
            buffer: BufferId::Context,
            row: 0,
            byte: 0,
        };
        let anchor = self.cursor.filter(|_| self.anchored);
        let index = match jump {
            Jump::Stay => return None,
            Jump::Search => self.at_or_after(anchor.or(position).unwrap_or(start)) % count,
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
    use crate::action::Scroll;
    use crate::components::context::size;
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
            self.find.on_action(action);
        }

        fn search(&mut self, query: &str) {
            for c in query.chars() {
                self.act(Action::Edit(Edit::Type(c)));
            }
        }

        fn render(&mut self, data: &AppData) -> String {
            text(&draw(80, 30, |frame| {
                let anchor = &data.session.cursor;
                self.find.render(
                    frame,
                    frame.area(),
                    data,
                    anchor,
                    &mut self.transcript,
                    true,
                )
            }))
        }

        fn finder(&self) -> &Finder {
            self.find.finder.as_ref().unwrap()
        }

        fn current(&self) -> Option<Hit> {
            let finder = self.finder();
            finder.current().map(|at| finder.hits[at].clone())
        }

        fn position(&self) -> Option<Loc> {
            let rows = Rows {
                head: self.find.context.lines(),
                transcript: &self.transcript,
            };
            rows.position(self.find.scroll.as_ref()?.offset)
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
    fn the_pane_shows_the_context_then_the_messages() {
        let data = data(2);
        let mut pane = Pane::open(None);
        pane.render(&data);
        pane.act(Action::Scroll(Scroll::Top));
        let screen = pane.render(&data);
        let at = |needle: &str| screen.find(needle);
        assert!(at("Round 2").is_some(), "{screen}");
        assert!(at("━━ Preamble") < at("Context 1: gate"), "{screen}");
        assert!(at("Context 1: gate") < at("━━ Messages"), "{screen}");
        assert!(at("━━ Messages") < at("System note 0."), "{screen}");
        assert!(at("Context 0: gate").is_none(), "{screen}");
    }

    #[test]
    fn the_head_line_counts_the_messages_and_follows_the_round_in_flight() {
        let mut data = data(1);
        let mut pane = Pane::open(None);
        let committed = history_bytes(&data, &data.session.cursor, None);
        assert!(committed > 0);
        let screen = pane.render(&data);
        let first = screen.lines().next().unwrap();
        assert!(
            first.contains(&format!("messages {}", size(committed))),
            "{first}"
        );

        for event in live_events() {
            feed(&mut data, None, event);
        }
        let live = history_bytes(&data, &data.session.cursor, None);
        assert!(live > committed);
        let screen = pane.render(&data);
        let first = screen.lines().next().unwrap();
        assert!(
            first.contains(&format!("messages {}", size(live))),
            "{first}"
        );
    }

    #[test]
    fn steps_go_down_the_pane_and_wrap() {
        let data = data(2);
        let mut pane = Pane::open(None);
        pane.render(&data);
        pane.search("gate");
        pane.render(&data);

        let hits = pane.finder().hits.clone();
        assert_eq!(hits[0].buffer, BufferId::Context);
        assert!(hits[1..].iter().all(|hit| hit.buffer != BufferId::Context));
        assert_eq!(hits.last().unwrap().buffer, BufferId::Transcript(1));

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
    fn a_search_starts_at_the_top_of_the_view() {
        let data = data(3);
        let mut pane = Pane::open(None);
        pane.render(&data);
        let position = pane.position().unwrap();
        assert!(
            position.buffer > BufferId::Context,
            "find opens where the chat was"
        );

        pane.search("gate");
        pane.render(&data);
        let finder = pane.finder();
        let wanted = &finder.hits[finder.at_or_after(position) % finder.hits.len()];
        assert_eq!(pane.current().as_ref(), Some(wanted));
    }

    #[test]
    fn a_scroll_by_hand_moves_the_start_of_the_next_jump() {
        let data = data(3);
        let mut pane = Pane::open(None);
        pane.render(&data);
        pane.search("gate");
        pane.render(&data);
        pane.act(Action::Scroll(Scroll::Top));
        pane.render(&data);
        pane.act(Action::Select(Select::Next));
        let screen = pane.render(&data);
        assert_eq!(pane.current().unwrap().buffer, BufferId::Context);
        assert!(screen.contains("[1/"), "{screen}");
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
        pane.act(Action::Scroll(Scroll::Top));
        pane.render(&data);

        for event in live_events() {
            feed(&mut data, None, event);
        }
        let event = StreamEvent::from(HarnessEvent::AgentContext {
            worker_id: None,
            context: context("Lore Master", "live road"),
        });
        data.streaming.on_stream_event(event, &mut data.session);
        let screen = pane.render(&data);
        assert!(screen.contains("Live round"), "{screen}");
        assert!(
            pane.finder().hits.len() > committed,
            "the round in flight adds hits"
        );

        let end = StreamEvent::End {
            output: output(RoundEnd::Completed { op: None }, Awaiting::Message),
        };
        data.streaming.on_stream_event(end, &mut data.session);
        let screen = pane.render(&data);
        assert_eq!(pane.finder().query.text, "road");
        assert!(pane.finder().cursor.is_none());
        assert!(screen.contains("matches]"), "{screen}");
        assert!(pane.find.scroll.as_ref().unwrap().sticky);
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
        pane.act(Action::Scroll(Scroll::Top));
        let screen = pane.render(&data);
        assert!(screen.contains("scout gate"), "{screen}");
        assert!(!screen.contains("master gate"), "{screen}");
        assert!(
            pane.finder()
                .hits
                .iter()
                .all(|hit| hit.buffer != BufferId::Transcript(1))
        );
    }
}
