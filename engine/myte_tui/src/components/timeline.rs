use myte_core::icons;
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

use indexmap::IndexMap;

use myte_dm::message::{Message, UserContent};
use myte_dm::round::{CommandRecord, RoundStep};
use myte_dm::session::{RoundEnd, SessionOp};
use myte_dm::tools::WorkerId;
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Style, Stylize};
use ratatui::text::{Line, Span};
use unicode_width::UnicodeWidthStr;

use crate::action::{Action, Select};
use crate::components::work_tree::RoundLabel;
use crate::memo::Memo;
use crate::pane::{AgentSelection, Pane};
use crate::session::checkpoint::{Node, NodeKind};
use crate::session::{Checkpoint, CheckpointId, NodesKey, Transcript};
use crate::state::streaming::{Streaming, StreamingStatus};
use crate::state::{AppData, Effect, ScrollState};
use crate::ui::fit;

const SEPARATOR: &str = "┊";

/// Display width of the separator next to a full cell.
const SEPARATOR_WIDTH: u16 = 3;

/// Display width of the separator between two folded cells.
const NARROW_SEPARATOR_WIDTH: u16 = 1;

/// Narrowest full agent cell, without the separator. Cells grow to fill the pane
/// when the agents leave room.
const MIN_CELL_WIDTH: u16 = 27;

/// Width of a folded cell: three slots of two cells, one glyph each.
/// A worker ID is six characters, so it fits the head of a folded cell.
const FOLDED_WIDTH: u16 = 6;

/// Read-only table of the rounds of one checkpoint: the anchor. The round in flight shows
/// only when the anchor is the cursor.
/// Each row is an event, each column is an agent. When all agents fit, all show in full.
/// Else only the column in view shows in full, and the others fold to their glyphs.
/// Left and Right select an agent, and the folded columns scroll to keep it in view.
/// The selection is the [`AgentSelection`] of the anchor, shared with the agents pane. A
/// selected worker with no column shows the master selected. Enter opens the chat of the
/// selected agent.
///
/// While a round streams into the anchor, the view drifts: each new event moves the view to
/// the bottom and to the column of the event. The selection stays, and Left or Right shows
/// it again until the next event. When the round ends, the view shows the selected column.
/// A timeline of another checkpoint has no round in flight, so it never drifts.
///
/// The rows of the committed nodes are cached by the node list, see [`NodesKey`]. Nodes
/// never change, so only this key matters. The round in flight and the age labels build at
/// draw time, and only the visible rows draw. Keep values that change over time
/// out of [`Committed`]: store their inputs, as [`RoundLabel`] does. Debug builds check the
/// cache, see [`Memo::get`].
pub struct Timeline {
    scroll: ScrollState,
    /// The first column in view, when the folded columns do not all fit.
    first_column: usize,
    follow: Follow,
    committed: Memo<NodesKey, Committed>,
}

impl Default for Timeline {
    fn default() -> Self {
        let mut scroll = ScrollState::pager();
        scroll.bottom();
        Self {
            scroll,
            first_column: 0,
            follow: Follow::default(),
            committed: Memo::default(),
        }
    }
}

impl Timeline {
    /// Start at the bottom, with no drift.
    pub fn on_show(&mut self) {
        self.scroll.bottom();
        self.follow = Follow::default();
    }

    pub fn on_action(
        &mut self,
        action: Action,
        data: &AppData,
        anchor: &CheckpointId,
        selection: &mut AgentSelection,
    ) -> Option<Effect> {
        let table = table(&mut self.committed, data, anchor);
        let last = table.agent_count() - 1;
        let selected = table.column(selection.get(anchor));
        match action {
            Action::Select(Select::Left) => {
                selection.set(anchor, table.agent(selected.saturating_sub(1)).id.clone());
                self.follow.drift = None;
            }
            Action::Select(Select::Right) => {
                selection.set(anchor, table.agent((selected + 1).min(last)).id.clone());
                self.follow.drift = None;
            }
            Action::Submit => return Some(Effect::Show(chat(&table, selected, anchor))),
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
        let count = table.agent_count();
        let selected = table.column(selection.get(anchor));
        if self.follow.update(table.is_live(), table.live_counts()) {
            self.scroll.bottom();
        }
        let target = self
            .follow
            .drift
            .map_or(selected, |column| column.min(count - 1));
        let grid = grid(&mut self.first_column, target, count, area);

        let [head_area, body_area] =
            Layout::vertical([Constraint::Length(3), Constraint::Fill(1)]).areas(area);
        let drifting = self.follow.drift.is_some();
        table.draw_head(frame, head_area, &grid, selected, drifting);

        let rows = table.row_count();
        if rows == 0 {
            self.scroll.readjust(body_area.height, 1);
            let empty = Line::from("No rounds in this checkpoint yet.".dark_gray().italic());
            frame.render_widget(empty, body_area);
            return;
        }
        self.scroll.readjust(body_area.height, rows);
        let visible = table.rows().skip(self.scroll.offset);
        for (y, row) in (body_area.y..body_area.bottom()).zip(visible) {
            row.draw(frame, &grid, line_at(body_area, y));
        }
    }
}

/// Finds the new events of the round in flight, and moves the drift.
#[derive(Default)]
struct Follow {
    /// The count of live events per column at the last draw. `None` until the first draw.
    seen: Option<Vec<usize>>,
    /// The column of the newest event, while the view drifts.
    drift: Option<usize>,
}

impl Follow {
    /// Compare `counts` with the last draw. Returns true when a column got a new event, and
    /// drifts to it. When more columns got one, the rightmost wins.
    /// With no round in flight, the drift ends.
    fn update(&mut self, live: bool, counts: Vec<usize>) -> bool {
        let seen = self.seen.replace(counts);
        if !live {
            self.drift = None;
            return false;
        }
        let (Some(seen), Some(counts)) = (seen, &self.seen) else {
            return false;
        };
        let grown = counts
            .iter()
            .enumerate()
            .rev()
            .find(|(column, n)| **n > seen.get(*column).copied().unwrap_or(0));
        let Some((column, _)) = grown else {
            return false;
        };
        self.drift = Some(column);
        true
    }
}

/// The grid of `count` columns in `area`. When all columns fit at [`MIN_CELL_WIDTH`],
/// all show in full. Else `target` shows in full and the other columns fold.
/// When the folded columns do not all fit, a window of columns shows. The window
/// always holds `target`, and moves only to keep it in view.
fn grid(first_column: &mut usize, target: usize, count: usize, area: Rect) -> Grid {
    let all = usize::from(MIN_CELL_WIDTH + SEPARATOR_WIDTH) * count;
    if all <= usize::from(area.width + SEPARATOR_WIDTH) {
        *first_column = 0;
        return Grid::new(&(0..count).collect::<Vec<_>>(), area);
    }
    let wide = 2 * (SEPARATOR_WIDTH - NARROW_SEPARATOR_WIDTH);
    let folds =
        area.width.saturating_sub(MIN_CELL_WIDTH + wide) / (FOLDED_WIDTH + NARROW_SEPARATOR_WIDTH);
    let window = (usize::from(folds) + 1).min(count);
    let first = (*first_column)
        .clamp((target + 1).saturating_sub(window), target)
        .min(count - window);
    *first_column = first;
    Grid::folded(&(first..first + window).collect::<Vec<_>>(), target, area)
}

/// The table of the anchor checkpoint. The committed part comes from the cache.
/// The chat of the agent in `column`.
fn chat(table: &Table, column: usize, anchor: &CheckpointId) -> Pane {
    match &table.agent(column).id {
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

/// The shown columns, each with a fixed x and width. Each cell draws in its own area,
/// so a symbol that the terminal draws wider than measured cannot move the cells after it.
struct Grid {
    /// The shown cells, left to right.
    cells: Vec<GridCell>,
}

struct GridCell {
    column: usize,
    x: u16,
    width: u16,
    folded: bool,
}

impl Grid {
    /// Split `area` among `shown` columns, all in full. The first cells take the remainder
    /// of the split, one column each.
    fn new(shown: &[usize], area: Rect) -> Self {
        let count = u16::try_from(shown.len()).unwrap_or(u16::MAX).max(1);
        let room = area.width.saturating_sub(SEPARATOR_WIDTH * (count - 1));
        let base = (room / count).max(MIN_CELL_WIDTH);
        let extra = room.saturating_sub(base * count);
        let widths = (0..count).map(|i| base + u16::from(i < extra));
        Self::place(shown, None, widths, area)
    }

    /// Fold all `shown` columns but `full`, which takes the rest of `area`.
    fn folded(shown: &[usize], full: usize, area: Rect) -> Self {
        let folds = u16::try_from(shown.len().saturating_sub(1)).unwrap_or(u16::MAX);
        let separators: u16 = shown
            .windows(2)
            .map(|pair| separator_width(pair.contains(&full)))
            .sum();
        let rest = area.width.saturating_sub(FOLDED_WIDTH * folds + separators);
        let widths = shown
            .iter()
            .map(|column| if *column == full { rest } else { FOLDED_WIDTH });
        Self::place(shown, Some(full), widths, area)
    }

    /// Place `shown` columns left to right in `area`. All but `full` fold, if it is set.
    fn place(
        shown: &[usize],
        full: Option<usize>,
        widths: impl Iterator<Item = u16>,
        area: Rect,
    ) -> Self {
        let folded = |column: usize| full.is_some_and(|full| full != column);
        let mut x = area.x;
        let mut cells = Vec::<GridCell>::new();
        for (column, width) in shown.iter().copied().zip(widths) {
            if let Some(last) = cells.last() {
                let wide = !last.folded || !folded(column);
                x = x.saturating_add(separator_width(wide));
            }
            cells.push(GridCell {
                column,
                x,
                width,
                folded: folded(column),
            });
            x = x.saturating_add(width);
        }
        Self { cells }
    }

    fn columns(&self) -> impl Iterator<Item = usize> {
        self.cells.iter().map(|cell| cell.column)
    }

    /// Draw the separators of one row in `line`, then each cell with `cell`.
    fn draw(
        &self,
        frame: &mut Frame,
        line: Rect,
        mut cell: impl FnMut(&mut Frame, &GridCell, Rect),
    ) {
        let mut end = None;
        for grid_cell in &self.cells {
            if let Some(end) = end {
                let x = end + (grid_cell.x - end) / 2;
                let separator = Rect::new(x, line.y, 1, 1).intersection(line);
                frame.render_widget(SEPARATOR.dark_gray(), separator);
            }
            end = Some(grid_cell.x + grid_cell.width);
            let area = Rect::new(grid_cell.x, line.y, grid_cell.width, 1).intersection(line);
            cell(frame, grid_cell, area);
        }
    }
}

fn separator_width(wide: bool) -> u16 {
    if wide {
        SEPARATOR_WIDTH
    } else {
        NARROW_SEPARATOR_WIDTH
    }
}

/// Draw `span` in `area`, cut to fit.
fn draw_text(frame: &mut Frame, area: Rect, span: &Span) {
    let text = fit(&span.content, area.width.into());
    frame.render_widget(Span::styled(text, span.style), area);
}

/// One cell of a row: a glyph and a text. A folded column shows only the glyph.
#[derive(Clone, Default, PartialEq)]
struct Event {
    /// One to three glyphs. A command has emojis, other events have plain symbols.
    icon: String,
    text: String,
    style: Style,
}

impl Event {
    fn new(icon: impl Into<String>, text: impl Into<String>, style: Style) -> Self {
        Self {
            icon: icon.into(),
            text: text.into(),
            style,
        }
    }

    /// An event with no glyph. A folded column shows it as a dot.
    fn plain(text: impl Into<String>, style: Style) -> Self {
        Self::new("", text, style)
    }

    fn draw(&self, frame: &mut Frame, area: Rect, folded: bool) {
        if !folded {
            let text = match self.icon.as_str() {
                "" => self.text.clone(),
                icon => format!("{icon} {}", self.text),
            };
            draw_text(frame, area, &Span::styled(text, self.style));
            return;
        }
        let icon = match self.icon.as_str() {
            "" if !self.text.is_empty() => icons::dot(),
            icon => icon,
        };
        let icon = Span::raw(icon);
        let glyphs = icon.styled_graphemes(Style::default());
        for (glyph, x) in glyphs.zip((area.x..area.right()).step_by(2)) {
            let slot = Rect::new(x, area.y, 2, 1).intersection(area);
            frame.render_widget(Span::styled(glyph.symbol, self.style), slot);
        }
    }
}

/// One agent column. The first column is the master.
#[derive(PartialEq)]
struct Agent {
    /// `None` marks the master.
    id: Option<WorkerId>,
    name: String,
    title: String,
}

#[derive(PartialEq)]
enum Row {
    /// Spans the full width, at the start of each round.
    Divider(RoundLabel),
    /// Events of one moment, at most one per column.
    Events(Vec<(usize, Event)>),
}

impl Row {
    fn draw(&self, frame: &mut Frame, grid: &Grid, line: Rect) {
        match self {
            Row::Divider(label) => {
                frame.render_widget(label.divider(line.width.into()), line);
            }
            Row::Events(cells) => grid.draw(frame, line, |frame, grid_cell, area| {
                let event = cells.iter().find(|(c, _)| *c == grid_cell.column);
                if let Some((_, event)) = event {
                    event.draw(frame, area, grid_cell.folded);
                }
            }),
        }
    }
}

/// The agents and rows of the committed nodes of a checkpoint.
#[derive(PartialEq)]
struct Committed {
    /// The master, then the workers in first-seen order.
    agents: Vec<Agent>,
    columns: HashMap<WorkerId, usize>,
    rows: Vec<Row>,
    rounds: usize,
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
                (node.at(), step)
            })
            .collect::<Vec<_>>();

        let mut agents = vec![Agent {
            id: None,
            name: "Master".to_string(),
            title: String::new(),
        }];
        let mut columns = HashMap::new();
        for (_, step) in &steps {
            if let Step::Round(view) = step {
                add_workers(view, &mut columns, &mut agents, 0);
            }
        }

        let mut rows = Vec::new();
        let mut rounds = 0;
        for (at, step) in &steps {
            match step {
                Step::Round(view) => {
                    rounds += 1;
                    rows.push(Row::Divider(RoundLabel::Round(rounds, *at)));
                    RoundWalk::new(view, &columns, &mut rows).run();
                }
                Step::Lock(stamp) => {
                    rows.push(Row::Divider(RoundLabel::Locked(*at)));
                    let event = Event::plain(*stamp, Style::new().magenta());
                    rows.push(Row::Events(vec![(0, event)]));
                }
                Step::Import(key) => {
                    rows.push(Row::Divider(RoundLabel::Imported(*at)));
                    let event = Event::plain(*key, Style::new().cyan());
                    rows.push(Row::Events(vec![(0, event)]));
                }
                Step::Fault(message) => {
                    rows.push(Row::Divider(RoundLabel::Faulted(*at)));
                    let event = Event::new(icons::failure(), *message, Style::new().red());
                    rows.push(Row::Events(vec![(0, event)]));
                }
            }
        }
        Self {
            agents,
            columns,
            rows,
            rounds,
        }
    }
}

/// Give each worker of `view` that has no column yet the next column.
/// `first` is the column of the first entry of `agents`.
fn add_workers(
    view: &RoundView,
    columns: &mut HashMap<WorkerId, usize>,
    agents: &mut Vec<Agent>,
    first: usize,
) {
    for (id, worker) in &view.workers {
        if columns.contains_key(*id) {
            continue;
        }
        columns.insert((*id).clone(), first + agents.len());
        agents.push(Agent {
            id: Some((*id).clone()),
            name: worker.name.to_string(),
            title: format!("{} [{id}]", worker.title),
        });
    }
}

/// The committed part, then the round in flight, when there is one.
struct Table<'a> {
    committed: &'a Committed,
    /// The workers of the round in flight that no committed node has.
    agents: Vec<Agent>,
    rows: Vec<Row>,
}

impl<'a> Table<'a> {
    /// With no `streaming`, the table has no round in flight.
    fn of(committed: &'a Committed, streaming: Option<&'a Streaming>) -> Self {
        let mut table = Self {
            committed,
            agents: Vec::new(),
            rows: Vec::new(),
        };
        let Some(streaming) = streaming.filter(|streaming| streaming.is_streaming()) else {
            return table;
        };
        let view = RoundView::live(streaming);
        let mut columns = committed.columns.clone();
        add_workers(
            &view,
            &mut columns,
            &mut table.agents,
            committed.agents.len(),
        );
        let label = RoundLabel::Live(committed.rounds + 1, streaming.started_at);
        table.rows.push(Row::Divider(label));
        RoundWalk::new(&view, &columns, &mut table.rows).run();
        table
    }

    fn agent_count(&self) -> usize {
        self.committed.agents.len() + self.agents.len()
    }

    /// The column of `worker`. The master column stands in for a worker with no column.
    fn column(&self, worker: Option<&WorkerId>) -> usize {
        (0..self.agent_count())
            .find(|&column| self.agent(column).id.as_ref() == worker)
            .unwrap_or(0)
    }

    /// `true` when the table has a round in flight. Its rows start with a divider.
    fn is_live(&self) -> bool {
        !self.rows.is_empty()
    }

    fn agent(&self, column: usize) -> &Agent {
        let committed = &self.committed.agents;
        committed
            .get(column)
            .unwrap_or_else(|| &self.agents[column - committed.len()])
    }

    /// The count of events per column in the round in flight.
    fn live_counts(&self) -> Vec<usize> {
        let mut counts = vec![0; self.agent_count()];
        for row in &self.rows {
            if let Row::Events(cells) = row {
                for (column, _) in cells {
                    counts[*column] += 1;
                }
            }
        }
        counts
    }

    fn row_count(&self) -> usize {
        self.committed.rows.len() + self.rows.len()
    }

    fn rows(&self) -> impl Iterator<Item = &Row> {
        self.committed.rows.iter().chain(&self.rows)
    }

    /// The agent names, their titles and a rule. The name of the selected agent shows
    /// reversed. A folded column shows the worker ID and the name instead.
    /// The rule marks the columns hidden left and right with ‹ and ›.
    /// During a drift, the rule says so.
    fn draw_head(
        &self,
        frame: &mut Frame,
        area: Rect,
        grid: &Grid,
        selected: usize,
        drifting: bool,
    ) {
        grid.draw(frame, line_at(area, area.y), |frame, cell, area| {
            let agent = self.agent(cell.column);
            let name = match (&agent.id, cell.folded) {
                (Some(id), true) => id.to_string(),
                _ => agent.name.clone(),
            };
            let color = if cell.column == 0 {
                Color::Yellow
            } else {
                Color::Cyan
            };
            let mut style = Style::new().fg(color).bold();
            if cell.column == selected {
                style = style.reversed();
            }
            draw_text(frame, area, &Span::styled(name, style));
        });
        grid.draw(frame, line_at(area, area.y + 1), |frame, cell, area| {
            let agent = self.agent(cell.column);
            let title = match (&agent.id, cell.folded) {
                (Some(_), true) => &agent.name,
                (None, true) => "",
                (_, false) => &agent.title,
            };
            draw_text(frame, area, &title.gray());
        });

        let columns = grid.columns().collect::<Vec<_>>();
        let hidden_before = columns.first().copied().unwrap_or(0);
        let hidden_after = self.agent_count() - 1 - columns.last().copied().unwrap_or(0);
        let before = match hidden_before {
            0 => String::new(),
            n => format!("{}{n} ", icons::caret_left()),
        };
        let after = match hidden_after {
            0 => String::new(),
            n => format!(" {n}{}", icons::caret_right()),
        };
        let note = if drifting {
            format!(" {} following events ", icons::dotted_circle())
        } else {
            String::new()
        };
        let used = before.width() + note.width() + 2 + after.width();
        let rest = usize::from(area.width).saturating_sub(used);
        let rule = Line::from(vec![
            before.cyan(),
            "─".repeat(rest).dark_gray(),
            note.yellow().italic(),
            "──".dark_gray(),
            after.cyan(),
        ]);
        frame.render_widget(rule, line_at(area, area.y + 2));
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
    /// The last master cell: how the round ended, or the live master status.
    tail: Option<Event>,
}

struct WorkerView<'a> {
    name: &'a str,
    title: &'a str,
    parent: Option<&'a WorkerId>,
    /// The last cell of the worker: its end, or its live status.
    tail: Event,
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
            };
            (worker.id, view)
        });
        Self {
            chat: streaming.active_chat(None),
            workers: workers.collect(),
            commands: streaming.commands(),
            steps: Cow::Borrowed(streaming.steps()),
            tail: Some(status_event(streaming.status_for(None))),
        }
    }
}

/// Builds the rows of one round: one row per step, in the order of the steps.
/// A worker start also marks the call in the column of its parent.
/// The last row holds the tails of the workers that did not end, and the master tail.
struct RoundWalk<'a> {
    round: &'a RoundView<'a>,
    columns: &'a HashMap<WorkerId, usize>,
    rows: &'a mut Vec<Row>,
}

impl<'a> RoundWalk<'a> {
    fn new(
        round: &'a RoundView<'a>,
        columns: &'a HashMap<WorkerId, usize>,
        rows: &'a mut Vec<Row>,
    ) -> Self {
        Self {
            round,
            columns,
            rows,
        }
    }

    fn run(self) {
        let round = self.round;
        let commands = round
            .commands
            .iter()
            .map(|record| (record.cmd_id.as_str(), record))
            .collect::<HashMap<_, _>>();
        let mut ended = HashSet::new();
        self.rows
            .push(Row::Events(vec![(0, start_event(round.chat))]));

        for step in round.steps.iter() {
            let cells = match step {
                RoundStep::WorkerStart { worker_id } => {
                    let Some(worker) = round.workers.get(worker_id) else {
                        continue;
                    };
                    let cyan = Style::new().cyan();
                    vec![
                        (
                            self.column(worker.parent),
                            Event::new(icons::delegate(), worker.name, cyan),
                        ),
                        (
                            self.column(Some(worker_id)),
                            Event::new(icons::start(), "start", cyan.bold()),
                        ),
                    ]
                }
                RoundStep::Command { cmd_id } => {
                    let Some(record) = commands.get(cmd_id.as_str()) else {
                        continue;
                    };
                    vec![(
                        self.column(record.worker_id.as_ref()),
                        command_event(record),
                    )]
                }
                RoundStep::WorkerEnd { worker_id } => {
                    let Some(worker) = round.workers.get(worker_id) else {
                        continue;
                    };
                    if !ended.insert(worker_id) {
                        continue;
                    }
                    vec![(self.column(Some(worker_id)), worker.tail.clone())]
                }
            };
            self.rows.push(Row::Events(cells));
        }

        let mut last = round
            .workers
            .iter()
            .filter(|(id, _)| !ended.contains(**id))
            .map(|(id, worker)| (self.column(Some(id)), worker.tail.clone()))
            .collect::<Vec<_>>();
        last.extend(round.tail.clone().map(|tail| (0, tail)));
        if !last.is_empty() {
            self.rows.push(Row::Events(last));
        }
    }

    fn column(&self, agent: Option<&WorkerId>) -> usize {
        agent
            .and_then(|id| self.columns.get(id).copied())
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
