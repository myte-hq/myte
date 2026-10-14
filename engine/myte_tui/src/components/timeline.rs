use std::collections::{HashMap, HashSet, VecDeque};
use std::iter;
use std::time::{Duration, Instant};

use indexmap::IndexMap;
use jiff::Timestamp;

use myte_dm::message::{AssistantContent, Message, UserContent};
use myte_dm::round::CommandRecord;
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
use crate::session::checkpoint::NodeKind;
use crate::session::{Checkpoint, NodesKey, Transcript};
use crate::state::streaming::{Streaming, StreamingStatus};
use crate::state::{AppData, Effect, ScrollState};
use crate::ui::{age, fit};

const SEPARATOR: &str = " ┊ ";

/// Display width of the separator between two cells.
const SEPARATOR_WIDTH: u16 = 3;

/// Narrowest agent cell, without the separator. Cells grow to fill the pane
/// when the agents leave room.
const MIN_CELL_WIDTH: u16 = 27;

/// How long the user must leave the timeline alone before new events move the view.
const DRIFT_AFTER: Duration = Duration::from_secs(1);

/// Read-only table of the rounds of the active checkpoint, the round in flight included.
/// Each row is an event, each column is an agent. The master column stays pinned.
/// Left and Right select an agent, and the worker columns scroll to keep it in view.
/// Enter opens the chat of the selected agent.
///
/// When a new event arrives and the user pressed no key for [`DRIFT_AFTER`], the view
/// drifts: it shows the column of each new event and follows the bottom. The selection
/// stays. The next key ends the drift, restores the view and does nothing else.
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
    /// Start at the bottom, and wait [`DRIFT_AFTER`] before a drift.
    pub fn on_show(&mut self) {
        self.scroll.bottom();
        self.follow = Follow {
            last_input: Some(Instant::now()),
            ..Follow::default()
        };
    }

    pub fn on_action(&mut self, action: Action, data: &AppData) -> Option<Effect> {
        self.follow.last_input = Some(Instant::now());
        if let Some(drift) = self.follow.drift.take() {
            self.scroll.offset = drift.offset;
            self.first_worker = drift.first_worker;
            return None;
        }
        let table = Table::of(committed(&mut self.committed, data), &data.streaming);
        let last = table.agent_count() - 1;
        match action {
            Action::Select(Select::Left) => {
                self.selected = self.selected.min(last).saturating_sub(1)
            }
            Action::Select(Select::Right) => self.selected = (self.selected + 1).min(last),
            Action::Submit => {
                let pane = match &table.agent(self.selected.min(last)).id {
                    None => Pane::Chat,
                    Some(id) => Pane::Worker(id.clone()),
                };
                return Some(Effect::Show(pane));
            }
            _ => {
                if let Some(scroll) = action.pager_scroll() {
                    self.scroll.process(scroll);
                }
            }
        }
        None
    }

    pub fn render(&mut self, frame: &mut Frame, area: Rect, data: &AppData) {
        let table = Table::of(committed(&mut self.committed, data), &data.streaming);
        let count = table.agent_count();
        self.selected = self.selected.min(count - 1);
        self.follow
            .update(table.live_counts(), self.scroll.offset, self.first_worker);
        let target = match &self.follow.drift {
            Some(drift) => {
                self.scroll.bottom();
                drift.column.min(count - 1)
            }
            None => self.selected,
        };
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

/// Finds the new events of the round in flight, and starts or moves the drift.
#[derive(Default)]
struct Follow {
    /// The count of live events per column at the last draw. `None` until the first draw.
    seen: Option<Vec<usize>>,
    /// `None` when the user pressed no key since the timeline was made.
    last_input: Option<Instant>,
    drift: Option<Drift>,
}

/// The view follows the events, and keeps the view to restore.
struct Drift {
    /// The column of the newest event.
    column: usize,
    offset: usize,
    first_worker: usize,
}

impl Follow {
    /// Compare `counts` with the last draw. When a column got a new event and the user is
    /// idle, drift to it. When more columns got one, the rightmost wins.
    fn update(&mut self, counts: Vec<usize>, offset: usize, first_worker: usize) {
        let seen = self.seen.replace(counts);
        let (Some(seen), Some(counts)) = (seen, &self.seen) else {
            return;
        };
        let grown = counts
            .iter()
            .enumerate()
            .rev()
            .find(|(column, n)| **n > seen.get(*column).copied().unwrap_or(0));
        let Some((column, _)) = grown else {
            return;
        };
        match &mut self.drift {
            Some(drift) => drift.column = column,
            None if self.last_input.is_none_or(|at| at.elapsed() >= DRIFT_AFTER) => {
                self.drift = Some(Drift {
                    column,
                    offset,
                    first_worker,
                });
            }
            None => {}
        }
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

/// The committed part of the table, from the cache.
fn committed<'a>(memo: &'a mut Memo<NodesKey, Committed>, data: &AppData) -> &'a Committed {
    let (id, checkpoint) = data.session.active_checkpoint();
    memo.get(data.session.nodes_key(id), || Committed::of(checkpoint))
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
    fn of(checkpoint: &Checkpoint) -> Self {
        let steps = checkpoint
            .nodes()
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
    fn of(committed: &'a Committed, streaming: &Streaming) -> Self {
        let mut table = Self {
            committed,
            agents: Vec::new(),
            rows: Vec::new(),
        };
        if !streaming.is_streaming() {
            return table;
        }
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
    /// During a drift, the rule says how to return.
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
                    name = format!("‹{hidden_before} {name}");
                }
                if i + 1 == columns.len() && hidden_after > 0 {
                    name = format!("{name} {hidden_after}›");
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
            " ◌ following events · press a key to return "
        } else {
            ""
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
    /// The last master cell: how the round ended, or the live master status.
    tail: Option<Span<'static>>,
}

struct WorkerView<'a> {
    name: &'a str,
    title: &'a str,
    parent: Option<&'a WorkerId>,
    messages: &'a [Message],
    /// The last cell of the worker: its end, or its live status.
    tail: Span<'static>,
}

impl<'a> RoundView<'a> {
    fn committed(transcript: &'a Transcript, end: &RoundEnd) -> Self {
        let workers = transcript.workers.iter().map(|(id, run)| {
            let view = WorkerView {
                name: &run.name,
                title: &run.title,
                parent: run.parent.as_ref(),
                messages: &run.messages,
                tail: "■ end".dark_gray(),
            };
            (id, view)
        });
        Self {
            chat: &transcript.chat,
            workers: workers.collect(),
            commands: &transcript.commands,
            tail: Some(end_span(end)),
        }
    }

    fn live(streaming: &'a Streaming) -> Self {
        let workers = streaming.workers().map(|worker| {
            let tail = if worker.ended {
                "■ end".dark_gray()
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
                messages: worker.messages,
                tail,
            };
            (worker.id, view)
        });
        Self {
            chat: streaming.active_chat(None),
            workers: workers.collect(),
            commands: streaming.commands(),
            tail: Some(status_span(streaming.status_for(None))),
        }
    }
}

/// Builds the rows of one round. The transcript keeps no timestamps for events, so the walk
/// follows the tool calls of each agent in chat order. A worker call nests the rows of the
/// worker in place: the calling agent waits while its worker runs.
struct RoundWalk<'a> {
    round: &'a RoundView<'a>,
    columns: &'a HashMap<WorkerId, usize>,
    rows: &'a mut Vec<Row>,
    commands: HashMap<Option<WorkerId>, VecDeque<&'a CommandRecord>>,
    visited: HashSet<WorkerId>,
}

impl<'a> RoundWalk<'a> {
    fn new(
        round: &'a RoundView<'a>,
        columns: &'a HashMap<WorkerId, usize>,
        rows: &'a mut Vec<Row>,
    ) -> Self {
        let mut commands: HashMap<_, VecDeque<_>> = HashMap::new();
        for record in round.commands {
            commands
                .entry(record.worker_id.clone())
                .or_default()
                .push_back(record);
        }
        Self {
            round,
            columns,
            rows,
            commands,
            visited: HashSet::new(),
        }
    }

    fn run(mut self) {
        let round = self.round;
        self.push(0, start_span(round.chat));
        self.walk(None, round.chat);

        for id in round.workers.keys() {
            if !self.visited.contains(*id) {
                self.visit(id);
            }
        }
        let left = self
            .commands
            .values()
            .flatten()
            .map(|record| record.cmd_id.as_str())
            .collect::<HashSet<_>>();
        for record in round
            .commands
            .iter()
            .filter(|r| left.contains(r.cmd_id.as_str()))
        {
            let column = self.column(record.worker_id.as_ref());
            self.push(column, command_span(record));
        }

        if let Some(tail) = &round.tail {
            self.push(0, tail.clone());
        }
    }

    fn column(&self, agent: Option<&WorkerId>) -> usize {
        agent
            .and_then(|id| self.columns.get(id).copied())
            .unwrap_or(0)
    }

    fn push(&mut self, column: usize, span: Span<'static>) {
        self.rows.push(Row::Events(vec![(column, span)]));
    }

    fn walk(&mut self, agent: Option<&WorkerId>, messages: &'a [Message]) {
        let round = self.round;
        let column = self.column(agent);
        let calls = messages.iter().flat_map(|message| match message {
            Message::Assistant { content } => content
                .iter()
                .filter_map(|c| match c {
                    AssistantContent::ToolCall { tool_call } => Some(&tool_call.function.name),
                    _ => None,
                })
                .collect(),
            _ => Vec::new(),
        });
        for name in calls {
            let queue = self.commands.entry(agent.cloned()).or_default();
            if let Some(record) = queue.pop_front_if(|record| &record.name == name) {
                self.push(column, command_span(record));
                continue;
            }
            let worker = round.workers.iter().find(|(id, worker)| {
                !self.visited.contains(**id) && worker.parent == agent && worker.name == name
            });
            match worker {
                Some((id, _)) => {
                    let id = (*id).clone();
                    self.rows.push(Row::Events(vec![
                        (column, format!("⤷ {name}").cyan()),
                        (self.column(Some(&id)), "▶ start".cyan().bold()),
                    ]));
                    self.walk_worker(&id);
                }
                None => self.push(column, format!("⚙ {name}").magenta()),
            }
        }
    }

    fn visit(&mut self, id: &WorkerId) {
        self.push(self.column(Some(id)), "▶ start".cyan().bold());
        self.walk_worker(id);
    }

    fn walk_worker(&mut self, id: &WorkerId) {
        self.visited.insert(id.clone());
        let round = self.round;
        let Some(worker) = round.workers.get(id) else {
            return;
        };
        self.walk(Some(id), worker.messages);
        self.push(self.column(Some(id)), worker.tail.clone());
    }
}

/// A live status as a cell, for example "◌ Typing…".
fn status_span(status: &StreamingStatus) -> Span<'static> {
    match status.displayed_message() {
        Some(span) => Span::styled(format!("◌ {}", span.content), span.style),
        None => Span::raw(""),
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
        Some(text) => format!("▶ {}", text.trim()).bold(),
        None => "▶ continue".bold(),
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
        RoundEnd::Completed { op: None } => "✓ completed".green(),
        RoundEnd::Completed {
            op: Some(SessionOp::Checkpoint { .. }),
        } => "✓ opened a checkpoint".magenta(),
        RoundEnd::Completed {
            op: Some(SessionOp::Choices { .. }),
        } => "✓ offered choices".cyan(),
        RoundEnd::Failed { message, .. } => format!("✗ {message}").red(),
        RoundEnd::Interrupted => "⏸ interrupted".yellow(),
    }
}

#[cfg(test)]
mod tests {
    use myte_dm::event::{HarnessEvent, StreamEvent};
    use myte_dm::session::{Awaiting, GameMode, RoundEnd};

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
            timeline.render(frame, frame.area(), data)
        });
        let fresh = draw(width, 30, |frame| {
            Timeline::default().render(frame, frame.area(), data)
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

        data.session.undo();
        check(&mut timeline, &mut data, 160);
        data.session.redo();
        check(&mut timeline, &mut data, 160);

        let root = data.session.cursor.clone();
        data.session
            .create_checkpoint(GameMode::Edit, "At the gate".to_string(), None);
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
        let buffer = draw(60, 10, |frame| timeline.render(frame, frame.area(), data));
        text(&buffer).lines().next().unwrap().to_string()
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
    fn the_view_drifts_to_new_events_and_the_first_key_returns() {
        let mut data = app_data(Session::default());
        let mut timeline = Timeline::default();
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

        assert!(
            timeline
                .on_action(Action::Select(Select::Right), &data)
                .is_none()
        );
        assert_eq!(timeline.selected, 0);
        let back = head(&mut timeline, &data);
        assert!(back.contains("alpha"), "{back}");

        timeline.on_action(Action::Select(Select::Right), &data);
        timeline.on_action(Action::Select(Select::Right), &data);
        assert!(head(&mut timeline, &data).contains("bravo"));
        let effect = timeline.on_action(Action::Submit, &data);
        assert!(matches!(effect, Some(Effect::Show(Pane::Worker(id))) if id == ids[1]));

        start(&mut data, &WorkerId::new(), "delta");
        head(&mut timeline, &data);
        assert!(
            timeline.follow.drift.is_none(),
            "the user pressed a key less than 1 s ago"
        );
    }
}
