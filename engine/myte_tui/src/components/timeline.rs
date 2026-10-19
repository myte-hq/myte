use myte_core::icons;
use std::borrow::Cow;
use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};

use indexmap::IndexMap;

use myte_dm::message::{Message, UserContent};
use myte_dm::round::{CommandRecord, RoundStep};
use myte_dm::session::{RoundEnd, SessionOp};
use myte_dm::tools::WorkerId;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Style, Stylize};
use ratatui::text::{Line, Span};
use unicode_width::UnicodeWidthStr;

use crate::action::{Action, Select};
use crate::components::transcript::ChapterTarget;
use crate::components::work_tree::RoundLabel;
use crate::memo::Memo;
use crate::pane::{AgentSelection, Pane};
use crate::session::checkpoint::{Node, NodeKind};
use crate::session::{Checkpoint, CheckpointId, NodeId, NodesKey, Transcript};
use crate::state::streaming::{Streaming, StreamingStatus};
use crate::state::{AppData, Effect, ScrollState};
use crate::ui::{MID_DOT, fit};

/// The mark of a lane in front of each event: one for each lane of indent.
const LANE_INDENT: &str = "┊ ";

/// Display width of [`LANE_INDENT`].
const LANE_INDENT_WIDTH: u16 = 2;

/// Read-only table of the rounds of one checkpoint: the anchor. The round in flight shows
/// only when the anchor is the cursor.
///
/// Each row is one event in full text, indented by the lane of its agent. The master is lane
/// 0 and flush left. Workers get lanes in first-seen order. A worker shows its name, in bold,
/// on its start row, followed by the summary of its task in gray.
///
/// The cursor holds an [`EventKey`], so it stays on its event while rows insert before it.
/// Up and Down move to the previous and the next event, in row order, whatever the lane.
/// Left and Right jump to the closest event of the next lane that has one. Each move writes the agent of the lane into the
/// [`AgentSelection`] of the anchor, shared with the agents pane. Enter opens the chat of
/// that agent.
///
/// While a command is selected, all events in the lane of its agent show in bold, so the
/// author of the command shows.
///
/// Each checkpoint keeps its own cursor when the pane goes away. On entry, the cursor takes
/// the agent of the [`AgentSelection`]: it stays on its event when that event is in the lane
/// of the agent, else it goes to the last event of that lane. A chat selects its agent when
/// it shows, and the cycle views all show the selected agent, see [`PaneState::cycle_view`].
/// So a step from a command to its chat and back keeps the command selected.
///
/// [`PaneState::cycle_view`]: crate::pane::PaneState::cycle_view
///
/// Follow mode keeps the cursor on the newest event while a round streams into the anchor.
/// Any move away from the newest event ends it, and a move onto the newest event starts it
/// again. A plain scroll changes neither. The divider of the round in flight shows a note
/// while follow mode holds. A timeline of another checkpoint has no round in flight.
///
/// The rows of the committed nodes are cached by the node list, see [`NodesKey`]. Nodes
/// never change, so only this key matters. The round in flight and the age labels build at
/// draw time, and only the visible rows draw. Keep values that change over time
/// out of [`Committed`]: store their inputs, as [`RoundLabel`] does. Debug builds check the
/// cache, see [`Memo::get`].
pub struct Timeline {
    scroll: ScrollState,
    /// The cursor of each checkpoint, so each one keeps its event.
    cursors: HashMap<CheckpointId, Cursor>,
    /// The newest event at the last draw. A new one in follow mode scrolls to the bottom.
    newest: Option<EventKey>,
    /// Set by a move of the cursor: the next draw scrolls the cursor row into view.
    reveal: bool,
    committed: Memo<NodesKey, Committed>,
}

impl Default for Timeline {
    fn default() -> Self {
        let mut scroll = ScrollState::pager();
        scroll.bottom();
        Self {
            scroll,
            cursors: HashMap::new(),
            newest: None,
            reveal: false,
            committed: Memo::default(),
        }
    }
}

impl Timeline {
    /// Keep the cursor of `anchor`, and take the selected agent at the next resolve, see
    /// [`Cursor::adopt`]. The next draw scrolls the cursor row into view, or to the bottom in
    /// follow mode.
    pub fn on_show(&mut self, anchor: &CheckpointId) {
        self.cursor(anchor).adopt = true;
        self.newest = None;
        self.reveal = true;
    }

    /// What Enter does on the selected event of `anchor`, as of the last draw.
    pub fn enter_hint(&self, anchor: &CheckpointId) -> &'static str {
        let key = self.cursors.get(anchor).and_then(|cursor| cursor.key.as_ref());
        match key {
            Some(EventKey::Command(..)) => "Show command details",
            _ => "Agent chat",
        }
    }

    /// Forget the cursor of a deleted checkpoint.
    pub fn forget(&mut self, checkpoint: &CheckpointId) {
        self.cursors.remove(checkpoint);
    }

    fn cursor(&mut self, anchor: &CheckpointId) -> &mut Cursor {
        self.cursors.entry(anchor.clone()).or_insert_with(Cursor::new)
    }

    pub fn on_action(
        &mut self,
        action: Action,
        data: &AppData,
        anchor: &CheckpointId,
        selection: &mut AgentSelection,
    ) -> Option<Effect> {
        let table = table(&mut self.committed, data, anchor);
        let entries = table.entries();
        let cursor = self.cursors.entry(anchor.clone()).or_insert_with(Cursor::new);
        let at = cursor.resolve(&table, &entries, selection.get(anchor));
        match action {
            Action::Select(select @ (Select::Up | Select::Down | Select::Left | Select::Right)) => {
                if let Some(at) = at {
                    let to = neighbor(&entries, at, &select);
                    cursor.go(&entries, to);
                    selection.set(anchor, table.lane_id(entries[to].lane).cloned());
                    self.reveal = true;
                }
            }
            Action::Submit => {
                let entry = &entries[at?];
                return Some(table.open(entry, anchor));
            }
            _ => {
                if let Some(scroll) = action.pager_scroll() {
                    self.scroll.process(scroll);
                }
            }
        }
        None
    }

    pub fn render(
        &mut self,
        frame: &mut Frame,
        area: Rect,
        data: &AppData,
        anchor: &CheckpointId,
        selection: &AgentSelection,
    ) {
        let table = table(&mut self.committed, data, anchor);
        let entries = table.entries();
        let cursor = self.cursors.entry(anchor.clone()).or_insert_with(Cursor::new);
        let at = cursor.resolve(&table, &entries, selection.get(anchor));
        let following = cursor.follow;
        let newest = newest(&entries).map(|newest| entries[newest].key.clone());
        if following && newest != self.newest {
            self.scroll.bottom();
        }
        self.newest = newest;

        let rows = table.row_count();
        if rows == 0 {
            self.scroll.readjust(area.height, 1);
            let empty = Line::from("No rounds in this checkpoint yet.".dark_gray().italic());
            frame.render_widget(empty, area);
            return;
        }
        self.scroll.readjust(area.height, rows);
        let selected = at.map(|at| entries[at].row);
        if std::mem::take(&mut self.reveal)
            && let Some(row) = selected
        {
            let height = usize::from(area.height);
            if row < self.scroll.offset {
                self.scroll.to(row);
            } else if row >= self.scroll.offset + height {
                self.scroll.to(row + 1 - height);
            }
        }

        let author = at.and_then(|at| match entries[at].key {
            EventKey::Command(..) => Some(entries[at].lane),
            _ => None,
        });
        let offset = self.scroll.offset;
        let visible = table.rows().enumerate().skip(offset);
        for (y, (index, row)) in (area.y..area.bottom()).zip(visible) {
            let selected = selected == Some(index);
            row.draw(frame, line_at(area, y), selected, following, author);
        }
    }
}

/// Names one event, so the cursor can find it again when the rows move.
/// `slot` is the index of the round among the round nodes of the checkpoint, and the number of
/// round nodes for the round in flight. A committed round keeps its slot when it commits.
#[derive(Debug, Clone, PartialEq, Eq)]
enum EventKey {
    /// The start of a round, in the master lane.
    RoundStart(usize),
    /// A command, in the lane of the agent that ran it.
    Command(usize, String),
    /// The delegation of a worker, in the lane of its parent.
    WorkerDelegate(usize, WorkerId),
    /// The start of a worker, in its own lane.
    WorkerStart(usize, WorkerId),
    /// The end of a worker, in its own lane.
    WorkerEnd(usize, WorkerId),
    /// The end of a round, in the master lane.
    RoundEnd(usize),
    /// A lock, import or fault, in the master lane.
    NodeMark(NodeId),
    /// The live status of an agent. `None` marks the master.
    LiveStatus(Option<WorkerId>),
}

/// A selectable event of the table, in row order.
struct Entry<'a> {
    key: &'a EventKey,
    row: usize,
    lane: usize,
}

/// The index of the newest event: the last one, except for the live statuses at the end of
/// the round in flight, which are not events yet.
fn newest(entries: &[Entry]) -> Option<usize> {
    entries
        .iter()
        .rposition(|entry| !matches!(entry.key, EventKey::LiveStatus(_)))
        .or(entries.len().checked_sub(1))
}

/// The event that a move of `select` goes to from the event `at`. Stays at the ends.
fn neighbor(entries: &[Entry], at: usize, select: &Select) -> usize {
    let here = &entries[at];
    match select {
        Select::Up => at.saturating_sub(1),
        Select::Down => (at + 1).min(entries.len() - 1),
        Select::Left | Select::Right => {
            let lanes = entries.iter().map(|entry| entry.lane);
            let lane = if matches!(select, Select::Right) {
                lanes.filter(|&lane| lane > here.lane).min()
            } else {
                lanes.filter(|&lane| lane < here.lane).max()
            };
            let Some(lane) = lane else {
                return at;
            };
            entries
                .iter()
                .enumerate()
                .filter(|(_, entry)| entry.lane == lane)
                .min_by_key(|(_, entry)| (entry.row.abs_diff(here.row), Reverse(entry.row)))
                .map_or(at, |(index, _)| index)
        }
        Select::Prev | Select::Next => at,
    }
}

/// The selected event of one anchor, by key.
struct Cursor {
    key: Option<EventKey>,
    follow: bool,
    /// Set on entry: the next resolve takes the selected agent, see [`adopt`].
    adopt: bool,
}

impl Cursor {
    fn new() -> Self {
        Self {
            key: None,
            follow: true,
            adopt: false,
        }
    }

    /// The index of the selected event in `entries`. In follow mode, or when the event is
    /// gone, this is the newest event, and follow mode starts. `None` with no events.
    /// The first resolve after entry then moves to the selected `agent`, see [`adopt`].
    fn resolve(
        &mut self,
        table: &Table,
        entries: &[Entry],
        agent: Option<&WorkerId>,
    ) -> Option<usize> {
        let adopting = std::mem::take(&mut self.adopt);
        let newest = newest(entries)?;
        let found = match &self.key {
            Some(key) if !self.follow => entries.iter().position(|entry| entry.key == key),
            _ => None,
        };
        let at = found.unwrap_or_else(|| {
            self.follow = true;
            newest
        });
        self.key = Some(entries[at].key.clone());
        if adopting {
            let to = adopt(table, entries, at, agent);
            if to != at {
                self.go(entries, to);
            }
            return Some(to);
        }
        Some(at)
    }

    /// Select the event `to`. Follow mode holds only on the newest event.
    fn go(&mut self, entries: &[Entry], to: usize) {
        self.key = Some(entries[to].key.clone());
        self.follow = newest(entries) == Some(to);
    }
}

/// The event that the cursor takes on entry: `at` when it is in the lane of `agent`, else the
/// last event of that lane. A worker with no event in the table selects the master lane.
fn adopt(table: &Table, entries: &[Entry], at: usize, agent: Option<&WorkerId>) -> usize {
    let agent_of = |entry: &Entry| table.lane_id(entry.lane);
    let agent = agent.filter(|&id| entries.iter().any(|entry| agent_of(entry) == Some(id)));
    if agent_of(&entries[at]) == agent {
        return at;
    }
    (entries.iter())
        .rposition(|entry| agent_of(entry) == agent)
        .unwrap_or(at)
}

/// The chat of the agent. `None` marks the master.
fn chat(agent: Option<&WorkerId>, anchor: &CheckpointId) -> Pane {
    match agent {
        None => Pane::Chat(anchor.clone()),
        Some(id) => Pane::Worker(anchor.clone(), id.clone()),
    }
}

fn table<'a>(
    memo: &'a mut Memo<NodesKey, Committed>,
    data: &'a AppData,
    anchor: &CheckpointId,
) -> Table<'a> {
    let nodes = data
        .session
        .tree
        .get(anchor)
        .map_or(&[][..], Checkpoint::nodes);
    let committed = memo.get(data.session.nodes_key(anchor), || Committed::of(nodes));
    let live = data.session.cursor == *anchor;
    Table::of(committed, live.then_some(&data.streaming))
}

/// The row of `area` at `y`.
fn line_at(area: Rect, y: u16) -> Rect {
    Rect {
        y,
        height: 1,
        ..area
    }
}

/// The content of one row: a glyph, a text and an optional note.
#[derive(Clone, Default, PartialEq)]
struct Event {
    /// One to three glyphs. A command has emojis, other events have plain symbols.
    icon: String,
    text: String,
    style: Style,
    /// Gray text after `text`, cut first when the row is too narrow.
    note: String,
}

impl Event {
    fn new(icon: impl Into<String>, text: impl Into<String>, style: Style) -> Self {
        Self {
            icon: icon.into(),
            text: text.into(),
            style,
            note: String::new(),
        }
    }

    fn with_note(mut self, note: impl Into<String>) -> Self {
        self.note = note.into();
        self
    }

    /// An event with no glyph.
    fn plain(text: impl Into<String>, style: Style) -> Self {
        Self::new("", text, style)
    }

    /// `true` for an event with nothing to show, such as a status with no message.
    fn is_empty(&self) -> bool {
        self.icon.is_empty() && self.text.is_empty()
    }

    fn draw(&self, frame: &mut Frame, area: Rect, selected: bool, bold: bool) {
        let text = match self.icon.as_str() {
            "" => self.text.clone(),
            icon => {
                let pad = " ".repeat(2usize.saturating_sub(icon.width()));
                format!("{icon}{pad} {}", self.text)
            }
        };
        let mut style = self.style;
        let mut note_style = Style::new().gray();
        if bold {
            style = style.bold();
        }
        if selected {
            style = style.reversed();
            note_style = note_style.reversed();
        }
        let width = usize::from(area.width);
        let shown = fit(&text, width);
        let used = shown.trim_end().width();
        let room = width.saturating_sub(used);
        let line = if self.note.is_empty() || used < text.width() || room <= MID_DOT.width() {
            Line::from(Span::styled(shown, style))
        } else {
            let note = format!("{MID_DOT}{}", self.note);
            Line::from(vec![
                Span::styled(text, style),
                Span::styled(fit(&note, room), note_style),
            ])
        };
        frame.render_widget(line, area);
    }
}

/// An event in a lane.
#[derive(PartialEq)]
struct Placed {
    lane: usize,
    key: EventKey,
    event: Event,
}

#[derive(PartialEq)]
enum Row {
    /// Spans the full width, at the start of each round. Not selectable.
    Divider(RoundLabel),
    Event(Placed),
}

impl Row {
    /// Draw the row in `line`. `following` adds the follow note to the divider of the
    /// round in flight. The events in the lane `author` show in bold.
    fn draw(
        &self,
        frame: &mut Frame,
        line: Rect,
        selected: bool,
        following: bool,
        author: Option<usize>,
    ) {
        match self {
            Row::Divider(label) => {
                let note = match label {
                    RoundLabel::Live(..) if following => {
                        format!("{} following events", icons::dotted_circle())
                    }
                    _ => String::new(),
                };
                frame.render_widget(label.divider_noted(line.width.into(), &note), line);
            }
            Row::Event(placed) => {
                let indent = LANE_INDENT.repeat(placed.lane);
                let width = LANE_INDENT_WIDTH
                    .saturating_mul(u16::try_from(placed.lane).unwrap_or(u16::MAX));
                let indent_area = Rect::new(line.x, line.y, width, 1).intersection(line);
                frame.render_widget(indent.dark_gray(), indent_area);
                let area = Rect::new(
                    line.x.saturating_add(width),
                    line.y,
                    line.width.saturating_sub(width),
                    1,
                )
                .intersection(line);
                let bold = author == Some(placed.lane);
                placed.event.draw(frame, area, selected, bold);
            }
        }
    }
}

/// The lanes and rows of the committed nodes of a checkpoint.
#[derive(PartialEq)]
struct Committed {
    /// The agent of each lane: the master, then the workers in first-seen order.
    /// `None` marks the master.
    lanes: Vec<Option<WorkerId>>,
    lane_of: HashMap<WorkerId, usize>,
    rows: Vec<Row>,
    rounds: usize,
    /// The slot of the last round before each lock, import and fault node, if any.
    above: HashMap<NodeId, Option<usize>>,
}

impl Committed {
    fn of(nodes: &[Node]) -> Self {
        let steps = nodes
            .iter()
            .map(|node| {
                let step = match node.kind() {
                    NodeKind::Round(round) => {
                        Step::Round(RoundView::committed(&round.transcript, &round.end))
                    }
                    NodeKind::Lock { stamp } => Step::Lock(stamp),
                    NodeKind::Import { key, .. } => Step::Import(key),
                    NodeKind::Fault { message } => Step::Fault(message),
                };
                (node.at(), node.id(), step)
            })
            .collect::<Vec<_>>();

        let mut lanes = vec![None];
        let mut lane_of = HashMap::new();
        for (_, _, step) in &steps {
            if let Step::Round(view) = step {
                add_workers(view, &mut lane_of, &mut lanes, 0);
            }
        }

        let mut rows = Vec::new();
        let mut rounds = 0usize;
        let mut above = HashMap::new();
        for (at, id, step) in &steps {
            if !matches!(step, Step::Round(_)) {
                above.insert((*id).clone(), rounds.checked_sub(1));
            }
            let mark = |rows: &mut Vec<Row>, label, event| {
                rows.push(Row::Divider(label));
                let key = EventKey::NodeMark((*id).clone());
                rows.push(Row::Event(Placed {
                    lane: 0,
                    key,
                    event,
                }));
            };
            match step {
                Step::Round(view) => {
                    rows.push(Row::Divider(RoundLabel::Round(rounds + 1, *at)));
                    RoundWalk::new(view, &lane_of, rounds, &mut rows).run();
                    rounds += 1;
                }
                Step::Lock(stamp) => {
                    let event = Event::plain(*stamp, Style::new().magenta());
                    mark(&mut rows, RoundLabel::Locked(*at), event);
                }
                Step::Import(key) => {
                    let event = Event::plain(*key, Style::new().cyan());
                    mark(&mut rows, RoundLabel::Imported(*at), event);
                }
                Step::Fault(message) => {
                    let event = Event::new(icons::failure(), *message, Style::new().red());
                    mark(&mut rows, RoundLabel::Faulted(*at), event);
                }
            }
        }
        Self {
            lanes,
            lane_of,
            rows,
            rounds,
            above,
        }
    }
}

/// Give each worker of `view` that has no lane yet the next lane.
/// `first` is the lane of the first entry of `lanes`.
fn add_workers(
    view: &RoundView,
    lane_of: &mut HashMap<WorkerId, usize>,
    lanes: &mut Vec<Option<WorkerId>>,
    first: usize,
) {
    for id in view.workers.keys() {
        if lane_of.contains_key(*id) {
            continue;
        }
        lane_of.insert((*id).clone(), first + lanes.len());
        lanes.push(Some((*id).clone()));
    }
}

/// The committed part, then the round in flight, when there is one.
struct Table<'a> {
    committed: &'a Committed,
    /// The lanes of the workers of the round in flight that no committed node has.
    lanes: Vec<Option<WorkerId>>,
    rows: Vec<Row>,
}

impl<'a> Table<'a> {
    /// With no `streaming`, the table has no round in flight.
    fn of(committed: &'a Committed, streaming: Option<&'a Streaming>) -> Self {
        let mut table = Self {
            committed,
            lanes: Vec::new(),
            rows: Vec::new(),
        };
        let Some(streaming) = streaming.filter(|streaming| streaming.is_streaming()) else {
            return table;
        };
        let view = RoundView::live(streaming);
        let mut lane_of = committed.lane_of.clone();
        add_workers(&view, &mut lane_of, &mut table.lanes, committed.lanes.len());
        let label = RoundLabel::Live(committed.rounds + 1, streaming.started_at);
        table.rows.push(Row::Divider(label));
        RoundWalk::new(&view, &lane_of, committed.rounds, &mut table.rows).run();
        table
    }

    /// The agent of `lane`. `None` marks the master.
    fn lane_id(&self, lane: usize) -> Option<&WorkerId> {
        let committed = &self.committed.lanes;
        let id = committed
            .get(lane)
            .or_else(|| self.lanes.get(lane.checked_sub(committed.len())?));
        id.and_then(Option::as_ref)
    }

    /// What Enter does on `entry`: open the chat of the agent at the chapter that matches
    /// the event. A command opens its tool call block, unfolded. A live status opens the
    /// chat at the bottom.
    fn open(&self, entry: &Entry, anchor: &CheckpointId) -> Effect {
        let worker = |id: &WorkerId| Pane::Worker(anchor.clone(), id.clone());
        let (pane, target) = match entry.key {
            EventKey::RoundStart(slot) => (chat(None, anchor), ChapterTarget::First(*slot)),
            EventKey::Command(slot, cmd_id) => {
                let target = ChapterTarget::Command {
                    slot: *slot,
                    cmd_id: cmd_id.clone(),
                };
                (chat(self.lane_id(entry.lane), anchor), target)
            }
            EventKey::WorkerDelegate(slot, id) | EventKey::WorkerStart(slot, id) => {
                (worker(id), ChapterTarget::First(*slot))
            }
            EventKey::WorkerEnd(slot, id) => (worker(id), ChapterTarget::Last(*slot)),
            EventKey::RoundEnd(slot) => (chat(None, anchor), ChapterTarget::Last(*slot)),
            EventKey::NodeMark(id) => {
                let above = self.committed.above.get(id).copied().flatten();
                let target = above.map_or(ChapterTarget::Top, ChapterTarget::Last);
                (chat(None, anchor), target)
            }
            EventKey::LiveStatus(agent) => {
                return Effect::Show(chat(agent.as_ref(), anchor));
            }
        };
        Effect::ShowAt(pane, target)
    }

    fn row_count(&self) -> usize {
        self.committed.rows.len() + self.rows.len()
    }

    fn rows(&self) -> impl Iterator<Item = &Row> {
        self.committed.rows.iter().chain(&self.rows)
    }

    /// The selectable events, in row order.
    fn entries(&self) -> Vec<Entry<'_>> {
        self.rows()
            .enumerate()
            .filter_map(|(row, entry)| match entry {
                Row::Event(placed) => Some(Entry {
                    key: &placed.key,
                    row,
                    lane: placed.lane,
                }),
                Row::Divider(_) => None,
            })
            .collect()
    }
}

/// One committed node as the table reads it.
enum Step<'a> {
    Round(RoundView<'a>),
    Lock(&'a str),
    /// The key of the imported campaign file.
    Import(&'a str),
    /// The error of a round that stopped.
    Fault(&'a str),
}

/// One round as the walk reads it: a committed transcript, or the round in flight.
struct RoundView<'a> {
    chat: &'a [Message],
    workers: IndexMap<&'a WorkerId, WorkerView<'a>>,
    commands: &'a [CommandRecord],
    /// The steps of all agents, in the order they happened.
    steps: Cow<'a, [RoundStep]>,
    /// The last master event: how the round ended, or the live master status.
    tail: Option<Event>,
    /// `true` when `tail` is a live status.
    live: bool,
}

struct WorkerView<'a> {
    name: &'a str,
    /// The summary of the task of the worker.
    title: &'a str,
    parent: Option<&'a WorkerId>,
    /// The last event of the worker: its end, or its live status.
    tail: Event,
    /// `true` when `tail` is a live status.
    live: bool,
}

impl<'a> RoundView<'a> {
    /// A transcript from before [`Transcript::steps`] has none. Its commands then show
    /// in log order, with no worker starts.
    fn committed(transcript: &'a Transcript, end: &RoundEnd) -> Self {
        let workers = transcript.workers.iter().map(|(id, run)| {
            let view = WorkerView {
                name: &run.name,
                title: &run.title,
                parent: run.parent.as_ref(),
                tail: end_event(),
                live: false,
            };
            (id, view)
        });
        let steps = if transcript.steps.is_empty() {
            let commands = transcript.commands.iter().map(|record| RoundStep::Command {
                cmd_id: record.cmd_id.clone(),
            });
            Cow::Owned(commands.collect())
        } else {
            Cow::Borrowed(transcript.steps.as_slice())
        };
        Self {
            chat: &transcript.chat,
            workers: workers.collect(),
            commands: &transcript.commands,
            steps,
            tail: Some(round_end_event(end)),
            live: false,
        }
    }

    fn live(streaming: &'a Streaming) -> Self {
        let workers = streaming.workers().map(|worker| {
            let tail = if worker.ended {
                end_event()
            } else {
                status_event(streaming.status_for(Some(worker.id)))
            };
            let name = match worker.run.name.as_str() {
                "" => "worker",
                name => name,
            };
            let view = WorkerView {
                name,
                title: &worker.run.title,
                parent: worker.run.parent.as_ref(),
                tail,
                live: !worker.ended,
            };
            (worker.id, view)
        });
        Self {
            chat: streaming.active_chat(None),
            workers: workers.collect(),
            commands: streaming.commands(),
            steps: Cow::Borrowed(streaming.steps()),
            tail: Some(status_event(streaming.status_for(None))),
            live: true,
        }
    }
}

/// Builds the rows of one round: one row per step, in the order of the steps.
/// A worker start makes two rows: the delegation in the lane of its parent, then the start
/// in the lane of the worker.
/// The last rows hold the tails of the workers that did not end, and the master tail.
struct RoundWalk<'a> {
    round: &'a RoundView<'a>,
    lane_of: &'a HashMap<WorkerId, usize>,
    slot: usize,
    rows: &'a mut Vec<Row>,
}

impl<'a> RoundWalk<'a> {
    fn new(
        round: &'a RoundView<'a>,
        lane_of: &'a HashMap<WorkerId, usize>,
        slot: usize,
        rows: &'a mut Vec<Row>,
    ) -> Self {
        Self {
            round,
            lane_of,
            slot,
            rows,
        }
    }

    fn run(mut self) {
        let round = self.round;
        let slot = self.slot;
        let commands = round
            .commands
            .iter()
            .map(|record| (record.cmd_id.as_str(), record))
            .collect::<HashMap<_, _>>();
        let mut ended = HashSet::new();
        self.push(0, EventKey::RoundStart(slot), start_event(round.chat));

        for step in round.steps.iter() {
            match step {
                RoundStep::WorkerStart { worker_id } => {
                    let Some(worker) = round.workers.get(worker_id) else {
                        continue;
                    };
                    let cyan = Style::new().cyan();
                    let parent = self.lane(worker.parent);
                    let key = EventKey::WorkerDelegate(slot, worker_id.clone());
                    self.push(parent, key, Event::new(icons::delegate(), "delegate", cyan));
                    let lane = self.lane(Some(worker_id));
                    let key = EventKey::WorkerStart(slot, worker_id.clone());
                    let event =
                        Event::new(icons::start(), worker.name, cyan).with_note(worker.title);
                    self.push(lane, key, event);
                }
                RoundStep::Command { cmd_id } => {
                    let Some(record) = commands.get(cmd_id.as_str()) else {
                        continue;
                    };
                    let lane = self.lane(record.worker_id.as_ref());
                    let key = EventKey::Command(slot, cmd_id.clone());
                    self.push(lane, key, command_event(record));
                }
                RoundStep::WorkerEnd { worker_id } => {
                    let Some(worker) = round.workers.get(worker_id) else {
                        continue;
                    };
                    if !ended.insert(worker_id) {
                        continue;
                    }
                    let lane = self.lane(Some(worker_id));
                    let key = EventKey::WorkerEnd(slot, worker_id.clone());
                    self.push(lane, key, worker.tail.clone());
                }
            }
        }

        for (id, worker) in round.workers.iter() {
            if ended.contains(*id) {
                continue;
            }
            let key = if worker.live {
                EventKey::LiveStatus(Some((*id).clone()))
            } else {
                EventKey::WorkerEnd(slot, (*id).clone())
            };
            let lane = self.lane(Some(id));
            self.push(lane, key, worker.tail.clone());
        }
        if let Some(tail) = round.tail.clone() {
            let key = if round.live {
                EventKey::LiveStatus(None)
            } else {
                EventKey::RoundEnd(slot)
            };
            self.push(0, key, tail);
        }
    }

    /// Add a row. An event with nothing to show makes no row.
    fn push(&mut self, lane: usize, key: EventKey, event: Event) {
        if !event.is_empty() {
            self.rows.push(Row::Event(Placed { lane, key, event }));
        }
    }

    fn lane(&self, agent: Option<&WorkerId>) -> usize {
        agent
            .and_then(|id| self.lane_of.get(id).copied())
            .unwrap_or(0)
    }
}

/// A live status as a cell, for example "⏵ Typing…".
fn status_event(status: &StreamingStatus) -> Event {
    match status.displayed_message() {
        Some(span) => Event::new(status_glyph(status), span.content, span.style),
        None => Event::default(),
    }
}

fn status_glyph(status: &StreamingStatus) -> &'static str {
    match status {
        StreamingStatus::Paused => icons::paused(),
        StreamingStatus::Ready | StreamingStatus::Done => icons::stopped(),
        StreamingStatus::Failed => icons::failure(),
        StreamingStatus::Working
        | StreamingStatus::Thinking
        | StreamingStatus::Typing
        | StreamingStatus::Calling
        | StreamingStatus::Waiting => icons::running(),
    }
}

/// The first text that the user wrote in the round, or the first engine note.
fn start_event(chat: &[Message]) -> Event {
    let content = chat.iter().find_map(|message| match message {
        Message::User { content } => Some(content),
        _ => None,
    });
    let text = content.and_then(|content| {
        content.iter().find_map(|c| match c {
            UserContent::Text { text } => Some(text.trim().to_string()),
            _ => None,
        })
    });
    let text = text.unwrap_or_else(|| "continue".to_string());
    Event::new(icons::start(), text, Style::new().bold())
}

fn command_event(record: &CommandRecord) -> Event {
    let style = if !record.success {
        Style::new().red()
    } else if record.mutated {
        Style::new().green()
    } else {
        Style::new()
    };
    Event::new(record.icon.as_str(), record.summary.as_str(), style)
}

/// The end of a worker.
fn end_event() -> Event {
    Event::new(icons::stopped(), "end", Style::new().dark_gray())
}

/// The end of a round, in the master column.
fn round_end_event(end: &RoundEnd) -> Event {
    let (icon, text, style) = match end {
        RoundEnd::Completed { op: None } => (icons::check(), "completed", Style::new().green()),
        RoundEnd::Completed {
            op: Some(SessionOp::Checkpoint { .. }),
        } => (
            icons::check(),
            "opened a checkpoint",
            Style::new().magenta(),
        ),
        RoundEnd::Completed {
            op: Some(SessionOp::Choices { .. }),
        } => (icons::check(), "offered choices", Style::new().cyan()),
        RoundEnd::Failed { message, .. } => {
            (icons::failure(), message.as_str(), Style::new().red())
        }
        RoundEnd::Interrupted => (icons::paused(), "interrupted", Style::new().yellow()),
    };
    Event::new(icon, text, style)
}
