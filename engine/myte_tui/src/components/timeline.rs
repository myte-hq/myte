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

#[cfg(test)]
mod tests {
    use myte_dm::event::{HarnessEvent, StreamEvent};
    use myte_dm::session::{Author, Awaiting, GameMode, RoundEnd};

    use super::*;
    use crate::components::transcript::tests::{feed, live_events, round};
    use crate::session::Session;
    use crate::testing::{app_data, draw, text};

    fn none() -> AgentSelection {
        AgentSelection::default()
    }

    /// Draw the timeline, then a fresh timeline with no cache, and compare the two.
    /// Neither drifts: a fresh timeline sees no new events.
    fn check(timeline: &mut Timeline, data: &mut AppData, width: u16) {
        crate::testing::age(&mut data.session);
        timeline.on_show();
        let cached = draw(width, 30, |frame| {
            timeline.render(frame, frame.area(), data, &data.session.cursor, &none())
        });
        let fresh = draw(width, 30, |frame| {
            Timeline::default().render(frame, frame.area(), data, &data.session.cursor, &none())
        });
        assert_eq!(text(&cached), text(&fresh));
        assert_eq!(cached, fresh);
    }

    #[test]
    fn the_cached_timeline_matches_a_fresh_timeline_through_rounds() {
        let worker = WorkerId::new();
        let mut session = Session::default();
        session.append_round(round(0, Some(&worker)));
        session.append_round(round(1, None));
        let mut data = app_data(session);
        let mut timeline = Timeline::default();
        for width in [80, 160, 80] {
            check(&mut timeline, &mut data, width);
        }

        let live = WorkerId::new();
        let start = StreamEvent::Harness {
            ev: HarnessEvent::WorkerStart {
                id: live.clone(),
                parent_id: None,
                name: "scout".to_string(),
                title: "Scout".to_string(),
                prompt: "Find the mill.".to_string(),
            },
        };
        feed(&mut data, None, live_events()[0].clone());
        data.streaming.on_stream_event(start, &mut data.session);
        check(&mut timeline, &mut data, 160);
        for event in live_events() {
            feed(&mut data, Some(&live), event);
            check(&mut timeline, &mut data, 160);
        }

        let end = StreamEvent::End {
            output: crate::state::streaming::tests::output(
                RoundEnd::Completed { op: None },
                Awaiting::Message,
            ),
        };
        data.streaming.on_stream_event(end, &mut data.session);
        check(&mut timeline, &mut data, 160);

        data.session.undo(&mut String::new());
        check(&mut timeline, &mut data, 160);
        data.session.redo(&mut String::new());
        check(&mut timeline, &mut data, 160);

        let root = data.session.cursor.clone();
        data.session.create_checkpoint(
            GameMode::Edit,
            "At the gate".to_string(),
            None,
            Author::User,
        );
        check(&mut timeline, &mut data, 160);
        data.session.move_cursor(&root);
        check(&mut timeline, &mut data, 160);

        data.session = Session::default();
        check(&mut timeline, &mut data, 160);
    }

    fn start(data: &mut AppData, id: &WorkerId, name: &str) {
        let event = StreamEvent::Harness {
            ev: HarnessEvent::WorkerStart {
                id: id.clone(),
                parent_id: None,
                name: name.to_string(),
                title: name.to_string(),
                prompt: "Go.".to_string(),
            },
        };
        data.streaming.on_stream_event(event, &mut data.session);
    }

    fn head(timeline: &mut Timeline, data: &AppData, selection: &AgentSelection) -> String {
        let buffer = draw(60, 10, |frame| {
            timeline.render(frame, frame.area(), data, &data.session.cursor, selection)
        });
        text(&buffer).lines().next().unwrap().to_string()
    }

    #[test]
    fn a_timeline_off_the_cursor_shows_no_live_rows() {
        let mut session = Session::default();
        session.append_round(round(0, None));
        let root = session.cursor.clone();
        session.create_checkpoint(GameMode::Edit, "Gate".to_string(), None, Author::User);
        let mut data = app_data(session);
        feed(&mut data, None, live_events()[0].clone());
        let screen = |anchor: &CheckpointId| {
            text(&draw(120, 30, |frame| {
                Timeline::default().render(frame, frame.area(), &data, anchor, &none())
            }))
        };
        let stale = screen(&root);
        assert!(stale.contains("Round 1"), "{stale}");
        assert!(!stale.contains("live for"), "{stale}");
        assert!(screen(&data.session.cursor).contains("live for"));
    }

    #[test]
    fn an_emoji_cell_does_not_move_the_cells_after_it() {
        let grid = Grid::new(&[0, 1], Rect::new(0, 0, 57, 1));
        let x = || Event::plain("x", Style::new());
        let update = |icon| Event::new(icon, "Update a character", Style::new());
        let row = Row::Events(vec![(0, update("✏️👤")), (1, x())]);
        let plain = Row::Events(vec![(0, update("ab")), (1, x())]);
        let lines = [row, plain].map(|row| {
            let buffer = draw(57, 1, |frame| row.draw(frame, &grid, frame.area()));
            let x = buffer.content.iter().position(|c| c.symbol() == "x");
            (x, buffer.content.iter().position(|c| c.symbol() == "┊"))
        });
        assert_eq!(lines[0], lines[1]);
        assert_eq!(lines[0], (Some(30), Some(28)));
    }

    #[test]
    fn a_folded_cell_draws_each_glyph_in_its_own_slot() {
        let grid = Grid::folded(&[0, 1, 2], 2, Rect::new(0, 0, 40, 1));
        let style = Style::new();
        let row = Row::Events(vec![
            (0, Event::new("✏️👤🔗📌", "Update a character", style)),
            (1, Event::new(icons::start(), "start", style)),
            (2, Event::plain("x", style)),
        ]);
        let buffer = draw(40, 1, |frame| row.draw(frame, &grid, frame.area()));
        let at = |x: u16| buffer[(x, 0)].symbol().to_string();
        assert_eq!([at(0), at(2), at(4)], ["✏️", "👤", "🔗"]);
        assert_eq!([at(6), at(7), at(14), at(16)], ["┊", "▶", "┊", "x"]);
        assert!(!text(&buffer).contains("📌"));
        assert!(!text(&buffer).contains("Update"));
    }

    fn screen(data: &AppData, selection: &AgentSelection, width: u16) -> Vec<String> {
        let buffer = draw(width, 10, |frame| {
            Timeline::default().render(frame, frame.area(), data, &data.session.cursor, selection)
        });
        text(&buffer).lines().map(str::to_string).collect()
    }

    fn workers(data: &mut AppData) -> [WorkerId; 5] {
        feed(data, None, live_events()[0].clone());
        let ids = [(); 5].map(|()| WorkerId::new());
        for (id, name) in ids
            .iter()
            .zip(["alpha", "bravo", "charlie", "delta", "echo"])
        {
            start(data, id, name);
        }
        ids
    }

    #[test]
    fn a_long_agent_list_folds_all_but_the_selected_column() {
        let mut data = app_data(Session::default());
        let ids = workers(&mut data);
        let anchor = data.session.cursor.clone();
        let mut selection = none();
        selection.set(&anchor, Some(ids[1].clone()));

        let wide = screen(&data, &selection, 200);
        assert!(
            wide[0].contains("alpha") && wide[0].contains("echo"),
            "{wide:#?}"
        );

        let lines = screen(&data, &selection, 80);
        assert!(lines[0].contains("Master"), "{lines:#?}");
        assert!(lines[0].contains("bravo"), "{lines:#?}");
        assert!(lines[0].contains(&ids[0].to_string()), "{lines:#?}");
        assert!(!lines[0].contains("alpha"), "{lines:#?}");
        assert!(lines[1].contains("alpha"), "{lines:#?}");
        assert!(!lines[2].contains(icons::caret_left()), "{lines:#?}");
    }

    #[test]
    fn the_rule_counts_the_folded_columns_out_of_view() {
        let mut data = app_data(Session::default());
        let ids = workers(&mut data);
        let anchor = data.session.cursor.clone();
        let mut selection = none();
        let rule = |selection: &AgentSelection| screen(&data, selection, 40)[2].clone();

        assert!(rule(&selection).ends_with("4›"), "{}", rule(&selection));
        selection.set(&anchor, Some(ids[4].clone()));
        assert!(rule(&selection).starts_with("‹4"), "{}", rule(&selection));
        selection.set(&anchor, Some(ids[2].clone()));
        let middle = rule(&selection);
        assert!(
            middle.starts_with("‹2") && middle.ends_with("2›"),
            "{middle}"
        );
    }

    #[test]
    fn enter_opens_the_chat_of_the_selected_column() {
        let mut data = app_data(Session::default());
        let mut timeline = Timeline::default();
        let anchor = data.session.cursor.clone();
        feed(&mut data, None, live_events()[0].clone());
        let ids = [WorkerId::new(), WorkerId::new()];
        start(&mut data, &ids[0], "alpha");
        start(&mut data, &ids[1], "bravo");
        let mut enter = |selection: &mut AgentSelection| match timeline.on_action(
            Action::Submit,
            &data,
            &anchor,
            selection,
        ) {
            Some(Effect::Show(pane)) => pane,
            _ => panic!("Enter shows no pane"),
        };

        let mut selection = none();
        selection.set(&anchor, Some(ids[1].clone()));
        assert_eq!(
            enter(&mut selection),
            Pane::Worker(anchor.clone(), ids[1].clone())
        );
        let ghost = WorkerId::new();
        selection.set(&anchor, Some(ghost.clone()));
        assert_eq!(enter(&mut selection), Pane::Chat(anchor.clone()));
        assert_eq!(
            selection.get(&anchor),
            Some(&ghost),
            "a fallback keeps the entry"
        );
        selection.set(&anchor, None);
        assert_eq!(enter(&mut selection), Pane::Chat(anchor.clone()));
    }

    #[test]
    fn the_active_view_drifts_to_new_events_until_the_round_ends() {
        let mut data = app_data(Session::default());
        let mut timeline = Timeline::default();
        let anchor = data.session.cursor.clone();
        let mut selection = none();
        feed(&mut data, None, live_events()[0].clone());
        let ids = [WorkerId::new(), WorkerId::new(), WorkerId::new()];
        start(&mut data, &ids[0], "alpha");
        head(&mut timeline, &data, &selection);
        assert!(timeline.follow.drift.is_none());

        start(&mut data, &ids[1], "bravo");
        start(&mut data, &ids[2], "charlie");
        let drifted = head(&mut timeline, &data, &selection);
        assert!(drifted.contains("charlie"), "{drifted}");
        assert_eq!(selection.get(&anchor), None);

        timeline.on_action(
            Action::Select(Select::Right),
            &data,
            &anchor,
            &mut selection,
        );
        assert_eq!(selection.get(&anchor), Some(&ids[0]));
        assert!(head(&mut timeline, &data, &selection).contains("alpha"));

        start(&mut data, &WorkerId::new(), "delta");
        assert!(head(&mut timeline, &data, &selection).contains("delta"));
        let effect = timeline.on_action(Action::Submit, &data, &anchor, &mut selection);
        assert!(matches!(
            effect,
            Some(Effect::Show(Pane::Worker(id, worker))) if id == anchor && worker == ids[0]
        ));

        let end = StreamEvent::End {
            output: crate::state::streaming::tests::output(
                RoundEnd::Completed { op: None },
                Awaiting::Message,
            ),
        };
        data.streaming.on_stream_event(end, &mut data.session);
        assert!(head(&mut timeline, &data, &selection).contains("alpha"));
        assert!(timeline.follow.drift.is_none());
    }

    #[test]
    fn a_timeline_off_the_cursor_never_drifts() {
        let mut session = Session::default();
        let root = session.cursor.clone();
        session.create_checkpoint(GameMode::Edit, "Gate".to_string(), None, Author::User);
        let mut data = app_data(session);
        let mut timeline = Timeline::default();
        feed(&mut data, None, live_events()[0].clone());
        let draw_root = |timeline: &mut Timeline, data: &AppData| {
            draw(60, 10, |frame| {
                timeline.render(frame, frame.area(), data, &root, &none())
            });
        };
        draw_root(&mut timeline, &data);
        start(&mut data, &WorkerId::new(), "alpha");
        draw_root(&mut timeline, &data);
        assert!(timeline.follow.drift.is_none());
    }

    fn harness(data: &mut AppData, ev: HarnessEvent) {
        data.streaming
            .on_stream_event(StreamEvent::Harness { ev }, &mut data.session);
    }

    fn command(data: &mut AppData, worker: &WorkerId, summary: &str) {
        let record = CommandRecord {
            worker_id: Some(worker.clone()),
            cmd_id: summary.to_string(),
            name: "look".to_string(),
            icon: "i".to_string(),
            summary: summary.to_string(),
            success: true,
            mutated: false,
            message: String::new(),
        };
        harness(data, HarnessEvent::Command { record });
    }

    /// The row of each text in the drawn timeline.
    fn rows_of<const N: usize>(data: &AppData, texts: [&str; N]) -> [usize; N] {
        let buffer = draw(120, 30, |frame| {
            Timeline::default().render(frame, frame.area(), data, &data.session.cursor, &none())
        });
        let lines = text(&buffer);
        texts.map(|t| {
            lines
                .lines()
                .position(|line| line.contains(t))
                .unwrap_or_else(|| panic!("{t:?} is not in\n{lines}"))
        })
    }

    #[test]
    fn workers_that_run_at_once_interleave_live_and_committed() {
        let mut data = app_data(Session::default());
        feed(&mut data, None, live_events()[0].clone());
        let [a, b] = [WorkerId::new(), WorkerId::new()];
        start(&mut data, &a, "alpha");
        start(&mut data, &b, "bravo");
        command(&mut data, &a, "cmd a1");
        command(&mut data, &b, "cmd b1");
        command(&mut data, &a, "cmd a2");
        harness(&mut data, HarnessEvent::WorkerEnd { id: b.clone() });

        let texts = ["⤷ bravo", "cmd a1", "cmd b1", "cmd a2", "⏹ end"];
        let live = rows_of(&data, texts);
        assert!(live.is_sorted_by(|x, y| x < y), "{live:?}");

        let mut output = crate::state::streaming::tests::output(
            RoundEnd::Completed { op: None },
            Awaiting::Message,
        );
        output.command_log = data.streaming.commands().to_vec();
        output.steps = data.streaming.steps().to_vec();
        output.steps.push(RoundStep::WorkerEnd { worker_id: a });
        let end = StreamEvent::End { output };
        data.streaming.on_stream_event(end, &mut data.session);

        let committed = rows_of(&data, texts);
        assert_eq!(live, committed);
    }

    #[test]
    fn a_transcript_from_before_steps_loads_and_shows_its_commands() {
        let mut json = serde_json::to_value(Transcript::default()).unwrap();
        json.as_object_mut().unwrap().remove("steps");
        let transcript: Transcript = serde_json::from_value(json).unwrap();
        assert!(transcript.steps.is_empty());
    }
}
