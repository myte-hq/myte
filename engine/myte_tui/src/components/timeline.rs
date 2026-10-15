use myte_core::icons;
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::iter;
use std::time::{Duration, Instant};

use indexmap::IndexMap;
use jiff::Timestamp;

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
use crate::memo::Memo;
use crate::pane::Pane;
use crate::session::checkpoint::{Node, NodeKind};
use crate::session::{Checkpoint, CheckpointId, NodesKey, Transcript};
use crate::state::streaming::{Streaming, StreamingStatus};
use crate::state::{AppData, Effect, ScrollState};
use crate::ui::{age, fit};

const SEPARATOR: &str = " ┊ ";

/// Display width of the separator between two cells.
const SEPARATOR_WIDTH: u16 = 3;

/// Narrowest agent cell, without the separator. Cells grow to fill the pane
/// when the agents leave room.
const MIN_CELL_WIDTH: u16 = 27;

/// Read-only table of the rounds of one checkpoint: the anchor. The round in flight shows
/// only when the anchor is the cursor.
/// Each row is an event, each column is an agent. The master column stays pinned.
/// Left and Right select an agent, and the worker columns scroll to keep it in view.
/// Enter opens the main chat. Tab opens the chat of the selected agent, and Tab from a chat
/// selects its agent. The selection stays when the timeline is left.
///
/// While a round streams into the anchor, the view drifts: each new event moves the view to
/// the bottom and to the column of the event. The selection stays, and Left or Right shows
/// it again until the next event. When the round ends, the view shows the selected column.
/// A timeline of another checkpoint has no round in flight, so it never drifts.
///
/// The rows of the committed nodes are cached by the node list, see [`NodesKey`]. Nodes
/// never change, so only this key matters. The round in flight and the age labels build at
/// draw time, and only the visible rows draw. Keep values that change over time
/// out of [`Committed`]: store their inputs, as [`Label`] does. Debug builds check the
/// cache, see [`Memo::get`].
pub struct Timeline {
    scroll: ScrollState,
    /// The column of the selected agent. Column 0 is the master.
    selected: usize,
    /// The first worker in view right of the master, when the workers do not all fit.
    first_worker: usize,
    follow: Follow,
    committed: Memo<NodesKey, Committed>,
}

impl Default for Timeline {
    fn default() -> Self {
        let mut scroll = ScrollState::pager();
        scroll.bottom();
        Self {
            scroll,
            selected: 0,
            first_worker: 0,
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

    /// The chat of the selected agent.
    pub fn chat(&mut self, data: &AppData, anchor: &CheckpointId) -> Pane {
        let table = table(&mut self.committed, data, anchor);
        chat(&table, self.selected, anchor)
    }

    /// Select the column of `worker`, or the master column for `None`.
    /// A worker with no column keeps the selection.
    pub fn select_agent(
        &mut self,
        data: &AppData,
        anchor: &CheckpointId,
        worker: Option<&WorkerId>,
    ) {
        let table = table(&mut self.committed, data, anchor);
        if let Some(column) =
            (0..table.agent_count()).find(|&column| table.agent(column).id.as_ref() == worker)
        {
            self.selected = column;
        }
    }

    pub fn on_action(
        &mut self,
        action: Action,
        data: &AppData,
        anchor: &CheckpointId,
    ) -> Option<Effect> {
        let table = table(&mut self.committed, data, anchor);
        let last = table.agent_count() - 1;
        match action {
            Action::Select(Select::Left) => {
                self.selected = self.selected.min(last).saturating_sub(1);
                self.follow.drift = None;
            }
            Action::Select(Select::Right) => {
                self.selected = (self.selected + 1).min(last);
                self.follow.drift = None;
            }
            Action::Submit => return Some(Effect::Show(Pane::Chat(anchor.clone()))),
            _ => {
                if let Some(scroll) = action.pager_scroll() {
                    self.scroll.process(scroll);
                }
            }
        }
        None
    }

    pub fn render(&mut self, frame: &mut Frame, area: Rect, data: &AppData, anchor: &CheckpointId) {
        let table = table(&mut self.committed, data, anchor);
        let count = table.agent_count();
        self.selected = self.selected.min(count - 1);
        if self.follow.update(table.is_live(), table.live_counts()) {
            self.scroll.bottom();
        }
        let target = self
            .follow
            .drift
            .map_or(self.selected, |column| column.min(count - 1));
        let shown = shown(&mut self.first_worker, target, count, area.width);
        let grid = Grid::new(&shown, area);

        let [head_area, body_area] =
            Layout::vertical([Constraint::Length(3), Constraint::Fill(1)]).areas(area);
        let drifting = self.follow.drift.is_some();
        table.draw_head(frame, head_area, &grid, self.selected, drifting);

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

/// The columns to show in `width` cells: the master, then the workers in view.
/// The workers in view always hold `target`. When one column fits,
/// it shows `target` alone.
fn shown(first_worker: &mut usize, target: usize, count: usize, width: u16) -> Vec<usize> {
    let fits = width.saturating_sub(MIN_CELL_WIDTH) / (MIN_CELL_WIDTH + SEPARATOR_WIDTH) + 1;
    let window = usize::from(fits - 1);
    if window == 0 {
        return vec![target];
    }
    let workers = count - 1;
    let mut first = *first_worker;
    if let Some(worker) = target.checked_sub(1) {
        first = first.clamp((worker + 1).saturating_sub(window), worker);
    }
    first = first.min(workers.saturating_sub(window));
    *first_worker = first;
    iter::once(0)
        .chain((1..=workers).skip(first).take(window))
        .collect()
}

/// The table of the anchor checkpoint. The committed part comes from the cache.
/// The chat of the agent in `column`. A column past the last agent means the last agent.
fn chat(table: &Table, column: usize, anchor: &CheckpointId) -> Pane {
    let column = column.min(table.agent_count() - 1);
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
    /// The column, x and width of each shown cell, left to right.
    cells: Vec<(usize, u16, u16)>,
}

impl Grid {
    /// Split `area` among `shown` columns. The first cells take the remainder
    /// of the split, one column each.
    fn new(shown: &[usize], area: Rect) -> Self {
        let count = u16::try_from(shown.len()).unwrap_or(u16::MAX).max(1);
        let room = area.width.saturating_sub(SEPARATOR_WIDTH * (count - 1));
        let base = (room / count).max(MIN_CELL_WIDTH);
        let extra = room.saturating_sub(base * count);
        let mut x = area.x;
        let cells = shown
            .iter()
            .zip(0..)
            .map(|(column, i)| {
                let width = base + u16::from(i < extra);
                let cell = (*column, x, width);
                x = x.saturating_add(width + SEPARATOR_WIDTH);
                cell
            })
            .collect();
        Self { cells }
    }

    fn columns(&self) -> impl Iterator<Item = usize> {
        self.cells.iter().map(|(column, _, _)| *column)
    }

    /// Draw one row in `line`. `cell` gives the content of a column, if any.
    fn draw<'a>(&self, frame: &mut Frame, line: Rect, cell: impl Fn(usize) -> Option<Span<'a>>) {
        for (i, (column, x, width)) in self.cells.iter().enumerate() {
            if i > 0 {
                let separator = Rect::new(x - SEPARATOR_WIDTH, line.y, SEPARATOR_WIDTH, 1);
                frame.render_widget(SEPARATOR.dark_gray(), separator.intersection(line));
            }
            let Some(span) = cell(*column) else {
                continue;
            };
            let area = Rect::new(*x, line.y, *width, 1).intersection(line);
            let text = fit(&span.content, area.width.into());
            frame.render_widget(Span::styled(text, span.style), area);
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
    Divider(Label, Style),
    /// Events of one moment, at most one per column.
    Events(Vec<(usize, Span<'static>)>),
}

impl Row {
    fn draw(&self, frame: &mut Frame, grid: &Grid, line: Rect) {
        match self {
            Row::Divider(label, style) => {
                let text = format!("── {} ", label.text());
                let rest = usize::from(line.width).saturating_sub(text.width());
                let divider = Line::from(vec![
                    Span::styled(text, *style),
                    "─".repeat(rest).dark_gray(),
                ]);
                frame.render_widget(divider, line);
            }
            Row::Events(cells) => grid.draw(frame, line, |column| {
                cells
                    .iter()
                    .find(|(c, _)| *c == column)
                    .map(|(_, span)| span.clone())
            }),
        }
    }
}

/// The text of a divider. The ages in it change over time, so it builds at draw time.
#[derive(PartialEq)]
enum Label {
    Round(usize, Timestamp),
    Locked(Timestamp),
    Live(usize, Instant),
}

impl Label {
    fn text(&self) -> String {
        match self {
            Label::Round(n, at) => format!("Round {n} · {}", age(*at)),
            Label::Locked(at) => format!("Locked · {}", age(*at)),
            Label::Live(n, started) => {
                let elapsed = Duration::from_secs(started.elapsed().as_secs());
                format!(
                    "Round {n} · live for {}",
                    humantime::format_duration(elapsed)
                )
            }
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
                    let label = Label::Round(rounds, *at);
                    rows.push(Row::Divider(label, Style::new().gray().bold()));
                    RoundWalk::new(view, &columns, &mut rows).run();
                }
                Step::Lock(stamp) => {
                    rows.push(Row::Divider(
                        Label::Locked(*at),
                        Style::new().magenta().bold(),
                    ));
                    rows.push(Row::Events(vec![(0, stamp.to_string().magenta())]));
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
        let label = Label::Live(committed.rounds + 1, streaming.started_at);
        table
            .rows
            .push(Row::Divider(label, Style::new().yellow().bold()));
        RoundWalk::new(&view, &columns, &mut table.rows).run();
        table
    }

    fn agent_count(&self) -> usize {
        self.committed.agents.len() + self.agents.len()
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
    /// reversed. A name marks the columns hidden next to it with ‹ and ›.
    /// During a drift, the rule says so.
    fn draw_head(
        &self,
        frame: &mut Frame,
        area: Rect,
        grid: &Grid,
        selected: usize,
        drifting: bool,
    ) {
        let columns = grid.columns().collect::<Vec<_>>();
        let hidden_after = self.agent_count() - 1 - columns.last().copied().unwrap_or(0);
        let names = columns
            .iter()
            .enumerate()
            .map(|(i, column)| {
                let next = i.checked_sub(1).map_or(0, |p| columns[p] + 1);
                let hidden_before = column - next;
                let mut name = self.agent(*column).name.clone();
                if hidden_before > 0 {
                    name = format!("{}{hidden_before} {name}", icons::caret_left());
                }
                if i + 1 == columns.len() && hidden_after > 0 {
                    name = format!("{name} {hidden_after}{}", icons::caret_right());
                }
                let color = if *column == 0 {
                    Color::Yellow
                } else {
                    Color::Cyan
                };
                let mut style = Style::new().fg(color).bold();
                if *column == selected {
                    style = style.reversed();
                }
                (*column, Span::styled(name, style))
            })
            .collect::<HashMap<_, _>>();

        grid.draw(frame, line_at(area, area.y), |column| {
            names.get(&column).cloned()
        });
        grid.draw(frame, line_at(area, area.y + 1), |column| {
            Some(self.agent(column).title.as_str().gray())
        });
        let note = if drifting {
            format!(" {} following events ", icons::dotted_circle())
        } else {
            String::new()
        };
        let rest = usize::from(area.width).saturating_sub(note.width() + 2);
        let rule = Line::from(vec![
            "─".repeat(rest).dark_gray(),
            note.yellow().italic(),
            "──".dark_gray(),
        ]);
        frame.render_widget(rule, line_at(area, area.y + 2));
    }
}

/// One committed node as the table reads it.
enum Step<'a> {
    Round(RoundView<'a>),
    Lock(&'a str),
}

/// One round as the walk reads it: a committed transcript, or the round in flight.
struct RoundView<'a> {
    chat: &'a [Message],
    workers: IndexMap<&'a WorkerId, WorkerView<'a>>,
    commands: &'a [CommandRecord],
    /// The steps of all agents, in the order they happened.
    steps: Cow<'a, [RoundStep]>,
    /// The last master cell: how the round ended, or the live master status.
    tail: Option<Span<'static>>,
}

struct WorkerView<'a> {
    name: &'a str,
    title: &'a str,
    parent: Option<&'a WorkerId>,
    /// The last cell of the worker: its end, or its live status.
    tail: Span<'static>,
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
                tail: format!("{} end", icons::stopped()).dark_gray(),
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
            tail: Some(end_span(end)),
        }
    }

    fn live(streaming: &'a Streaming) -> Self {
        let workers = streaming.workers().map(|worker| {
            let tail = if worker.ended {
                format!("{} end", icons::stopped()).dark_gray()
            } else {
                status_span(streaming.status_for(Some(worker.id)))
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
            tail: Some(status_span(streaming.status_for(None))),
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
            .push(Row::Events(vec![(0, start_span(round.chat))]));

        for step in round.steps.iter() {
            let cells = match step {
                RoundStep::WorkerStart { worker_id } => {
                    let Some(worker) = round.workers.get(worker_id) else {
                        continue;
                    };
                    vec![
                        (
                            self.column(worker.parent),
                            format!("{} {}", icons::delegate(), worker.name).cyan(),
                        ),
                        (
                            self.column(Some(worker_id)),
                            format!("{} start", icons::start()).cyan().bold(),
                        ),
                    ]
                }
                RoundStep::Command { cmd_id } => {
                    let Some(record) = commands.get(cmd_id.as_str()) else {
                        continue;
                    };
                    vec![(self.column(record.worker_id.as_ref()), command_span(record))]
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
fn status_span(status: &StreamingStatus) -> Span<'static> {
    match status.displayed_message() {
        Some(span) => Span::styled(
            format!("{} {}", status_glyph(status), span.content),
            span.style,
        ),
        None => Span::raw(""),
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
fn start_span(chat: &[Message]) -> Span<'static> {
    let content = chat.iter().find_map(|message| match message {
        Message::User { content } => Some(content),
        _ => None,
    });
    let text = content.and_then(|content| {
        content.iter().find_map(|c| match c {
            UserContent::Text { text } => Some(text.clone()),
            _ => None,
        })
    });
    match text {
        Some(text) => format!("{} {}", icons::start(), text.trim()).bold(),
        None => format!("{} continue", icons::start()).bold(),
    }
}

fn command_span(record: &CommandRecord) -> Span<'static> {
    let text = format!("{} {}", record.icon, record.summary);
    let style = if !record.success {
        Style::new().red()
    } else if record.mutated {
        Style::new().green()
    } else {
        Style::new()
    };
    Span::styled(text, style)
}

fn end_span(end: &RoundEnd) -> Span<'static> {
    match end {
        RoundEnd::Completed { op: None } => format!("{} completed", icons::check()).green(),
        RoundEnd::Completed {
            op: Some(SessionOp::Checkpoint { .. }),
        } => format!("{} opened a checkpoint", icons::check()).magenta(),
        RoundEnd::Completed {
            op: Some(SessionOp::Choices { .. }),
        } => format!("{} offered choices", icons::check()).cyan(),
        RoundEnd::Failed { message, .. } => format!("{} {message}", icons::failure()).red(),
        RoundEnd::Interrupted => format!("{} interrupted", icons::paused()).yellow(),
    }
}

#[cfg(test)]
mod tests {
    use myte_dm::event::{HarnessEvent, StreamEvent};
    use myte_dm::session::{Author, Awaiting, GameMode, RoundEnd};

    use super::*;
    use crate::components::transcript::tests::{feed, live_events, round};
    use crate::session::Session;
    use crate::testing::{app_data, draw, text};

    /// Draw the timeline, then a fresh timeline with no cache, and compare the two.
    /// Neither drifts: a fresh timeline sees no new events.
    fn check(timeline: &mut Timeline, data: &mut AppData, width: u16) {
        crate::testing::age(&mut data.session);
        timeline.on_show();
        let cached = draw(width, 30, |frame| {
            timeline.render(frame, frame.area(), data, &data.session.cursor)
        });
        let fresh = draw(width, 30, |frame| {
            Timeline::default().render(frame, frame.area(), data, &data.session.cursor)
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
            false,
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

    fn head(timeline: &mut Timeline, data: &AppData) -> String {
        let buffer = draw(60, 10, |frame| {
            timeline.render(frame, frame.area(), data, &data.session.cursor)
        });
        text(&buffer).lines().next().unwrap().to_string()
    }

    #[test]
    fn a_timeline_off_the_cursor_shows_no_live_rows() {
        let mut session = Session::default();
        session.append_round(round(0, None));
        let root = session.cursor.clone();
        session.create_checkpoint(
            GameMode::Edit,
            "Gate".to_string(),
            None,
            Author::User,
            false,
        );
        let mut data = app_data(session);
        feed(&mut data, None, live_events()[0].clone());
        let screen = |anchor: &CheckpointId| {
            text(&draw(120, 30, |frame| {
                Timeline::default().render(frame, frame.area(), &data, anchor)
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
        let row = Row::Events(vec![(0, "✏️👤 Update a character".into()), (1, "x".into())]);
        let plain = Row::Events(vec![(0, "ab Update a character".into()), (1, "x".into())]);
        let lines = [row, plain].map(|row| {
            let buffer = draw(57, 1, |frame| row.draw(frame, &grid, frame.area()));
            let x = buffer.content.iter().position(|c| c.symbol() == "x");
            (x, buffer.content.iter().position(|c| c.symbol() == "┊"))
        });
        assert_eq!(lines[0], lines[1]);
        assert_eq!(lines[0], (Some(30), Some(28)));
    }

    #[test]
    fn a_chat_selects_its_column_and_the_column_picks_the_chat() {
        let mut data = app_data(Session::default());
        let mut timeline = Timeline::default();
        let anchor = data.session.cursor.clone();
        feed(&mut data, None, live_events()[0].clone());
        let ids = [WorkerId::new(), WorkerId::new()];
        start(&mut data, &ids[0], "alpha");
        start(&mut data, &ids[1], "bravo");
        let bravo = Pane::Worker(anchor.clone(), ids[1].clone());

        timeline.select_agent(&data, &anchor, Some(&ids[1]));
        assert_eq!(timeline.chat(&data, &anchor), bravo);
        timeline.select_agent(&data, &anchor, Some(&WorkerId::new()));
        assert_eq!(timeline.chat(&data, &anchor), bravo);
        timeline.select_agent(&data, &anchor, None);
        assert_eq!(timeline.chat(&data, &anchor), Pane::Chat(anchor.clone()));
    }

    #[test]
    fn the_active_view_drifts_to_new_events_until_the_round_ends() {
        let mut data = app_data(Session::default());
        let mut timeline = Timeline::default();
        let anchor = data.session.cursor.clone();
        feed(&mut data, None, live_events()[0].clone());
        let ids = [WorkerId::new(), WorkerId::new(), WorkerId::new()];
        start(&mut data, &ids[0], "alpha");
        head(&mut timeline, &data);
        assert!(timeline.follow.drift.is_none());

        start(&mut data, &ids[1], "bravo");
        start(&mut data, &ids[2], "charlie");
        let drifted = head(&mut timeline, &data);
        assert!(drifted.contains("charlie"), "{drifted}");
        assert_eq!(timeline.selected, 0);

        timeline.on_action(Action::Select(Select::Right), &data, &anchor);
        assert_eq!(timeline.selected, 1);
        assert!(head(&mut timeline, &data).contains("alpha"));

        start(&mut data, &WorkerId::new(), "delta");
        assert!(head(&mut timeline, &data).contains("delta"));
        let effect = timeline.on_action(Action::Submit, &data, &anchor);
        assert!(matches!(effect, Some(Effect::Show(Pane::Chat(id))) if id == anchor));
        assert_eq!(
            timeline.chat(&data, &anchor),
            Pane::Worker(anchor.clone(), ids[0].clone())
        );

        let end = StreamEvent::End {
            output: crate::state::streaming::tests::output(
                RoundEnd::Completed { op: None },
                Awaiting::Message,
            ),
        };
        data.streaming.on_stream_event(end, &mut data.session);
        assert!(head(&mut timeline, &data).contains("alpha"));
        assert!(timeline.follow.drift.is_none());
    }

    #[test]
    fn a_timeline_off_the_cursor_never_drifts() {
        let mut session = Session::default();
        let root = session.cursor.clone();
        session.create_checkpoint(
            GameMode::Edit,
            "Gate".to_string(),
            None,
            Author::User,
            false,
        );
        let mut data = app_data(session);
        let mut timeline = Timeline::default();
        feed(&mut data, None, live_events()[0].clone());
        let draw_root = |timeline: &mut Timeline, data: &AppData| {
            draw(60, 10, |frame| {
                timeline.render(frame, frame.area(), data, &root)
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
            Timeline::default().render(frame, frame.area(), data, &data.session.cursor)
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
