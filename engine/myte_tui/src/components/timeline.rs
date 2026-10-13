use std::collections::{HashMap, HashSet, VecDeque};
use std::time::Duration;

use indexmap::IndexMap;

use myte_dm::message::{AssistantContent, Message, UserContent};
use myte_dm::round::CommandRecord;
use myte_dm::session::{RoundEnd, SessionOp};
use myte_dm::tools::WorkerId;
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Style, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use unicode_width::UnicodeWidthStr;

use crate::action::{Action, Select};
use crate::session::checkpoint::NodeKind;
use crate::session::{Checkpoint, Transcript};
use crate::state::streaming::{Streaming, StreamingStatus};
use crate::state::{AppData, Effect, ScrollState};
use crate::ui::{age, fit};

const SEPARATOR: &str = " ┊ ";

/// Display width of the separator between two cells.
const SEPARATOR_WIDTH: usize = 3;

/// Narrowest agent cell, without the separator. Cells grow to fill the pane
/// when the agents leave room.
const MIN_CELL_WIDTH: usize = 27;

/// Read-only table of the rounds of the active checkpoint, the round in flight included.
/// Each row is an event, each column is an agent. The master column stays pinned,
/// Left and Right scroll the worker columns. The view follows the bottom until the user
/// scrolls up.
#[derive(Default)]
pub struct Timeline {
    scroll: ScrollState,
    first_worker: usize,
}

impl Timeline {
    pub fn on_action(&mut self, action: Action) -> Option<Effect> {
        match action {
            Action::Scroll(scroll) => self.scroll.process(scroll),
            Action::Select(Select::Left) => self.first_worker = self.first_worker.saturating_sub(1),
            Action::Select(Select::Right) => self.first_worker += 1,
            _ => {}
        }
        None
    }

    pub fn render(&mut self, frame: &mut Frame, area: Rect, data: &AppData) {
        let (_, checkpoint) = data.session.active_checkpoint();
        let table = Table::of(checkpoint, &data.streaming);

        let width = area.width as usize;
        let fits = width.saturating_sub(MIN_CELL_WIDTH) / (MIN_CELL_WIDTH + SEPARATOR_WIDTH) + 1;
        let workers = table.agents.len() - 1;
        self.first_worker = self.first_worker.min(workers.saturating_sub(fits - 1));
        let mut shown = vec![0];
        shown.extend((1..=workers).skip(self.first_worker).take(fits - 1));

        let [head_area, body_area] =
            Layout::vertical([Constraint::Length(3), Constraint::Fill(1)]).areas(area);

        let hidden_left = self.first_worker;
        let hidden_right = workers - hidden_left - (shown.len() - 1);
        let more = (shown.len() == 1 && hidden_right > 0)
            .then(|| format!("{SEPARATOR}{hidden_right} workers ›"));
        let reserved = more.as_deref().map_or(0, UnicodeWidthStr::width);
        let widths = cell_widths(shown.len(), width.saturating_sub(reserved));
        frame.render_widget(
            Paragraph::new(table.head(&shown, &widths, hidden_left, hidden_right, more, width)),
            head_area,
        );

        let body = if table.rows.is_empty() {
            vec![Line::from(
                "No rounds in this checkpoint yet.".dark_gray().italic(),
            )]
        } else {
            table
                .rows
                .iter()
                .map(|row| row.line(&shown, &widths, width))
                .collect()
        };
        self.scroll.readjust(body_area.height, body.len() as u16);
        frame.render_widget(
            Paragraph::new(body).scroll((self.scroll.offset, 0)),
            body_area,
        );
    }
}

/// Widths of `count` cells that fill `width` columns together with their separators.
/// The first cells take the remainder of the split, one column each.
fn cell_widths(count: usize, width: usize) -> Vec<usize> {
    let room = width.saturating_sub(SEPARATOR_WIDTH * count.saturating_sub(1));
    let base = (room / count).max(MIN_CELL_WIDTH);
    let extra = room.saturating_sub(base * count);
    (0..count).map(|i| base + usize::from(i < extra)).collect()
}

/// One agent column. The first column is the master.
struct Agent {
    name: String,
    title: String,
}

enum Row {
    /// Spans the full width, at the start of each round.
    Divider(String, Style),
    /// Events of one moment, at most one per column.
    Events(Vec<(usize, Span<'static>)>),
}

impl Row {
    fn line(&self, shown: &[usize], widths: &[usize], width: usize) -> Line<'static> {
        match self {
            Row::Divider(label, style) => {
                let text = format!("── {label} ");
                let rest = width.saturating_sub(text.width());
                Line::from(vec![
                    Span::styled(text, *style),
                    "─".repeat(rest).dark_gray(),
                ])
            }
            Row::Events(cells) => {
                let mut spans = Vec::new();
                for (i, (column, cell_width)) in shown.iter().zip(widths).enumerate() {
                    if i > 0 {
                        spans.push(SEPARATOR.dark_gray());
                    }
                    let cell = cells
                        .iter()
                        .find(|(c, _)| c == column)
                        .map(|(_, span)| span);
                    spans.push(match cell {
                        Some(span) => Span::styled(fit(&span.content, *cell_width), span.style),
                        None => " ".repeat(*cell_width).into(),
                    });
                }
                Line::from(spans)
            }
        }
    }
}

struct Table {
    agents: Vec<Agent>,
    rows: Vec<Row>,
}

impl Table {
    /// The nodes of `checkpoint`, then the round in flight, when there is one.
    fn of(checkpoint: &Checkpoint, streaming: &Streaming) -> Self {
        let committed = checkpoint
            .nodes
            .iter()
            .map(|node| {
                let step = match &node.kind {
                    NodeKind::Round(round) => {
                        Step::Round(RoundView::committed(&round.transcript, &round.end))
                    }
                    NodeKind::Lock { stamp } => Step::Lock(stamp),
                };
                (node.at, step)
            })
            .collect::<Vec<_>>();
        let live = streaming.is_streaming().then(|| RoundView::live(streaming));

        let mut agents = vec![Agent {
            name: "Master".to_string(),
            title: String::new(),
        }];
        let mut columns = HashMap::new();
        let views = committed.iter().filter_map(|(_, step)| match step {
            Step::Round(view) => Some(view),
            Step::Lock(_) => None,
        });
        for view in views.chain(live.as_ref()) {
            for (id, worker) in &view.workers {
                if columns.contains_key(*id) {
                    continue;
                }
                columns.insert((*id).clone(), agents.len());
                agents.push(Agent {
                    name: worker.name.to_string(),
                    title: format!("{} [{id}]", worker.title),
                });
            }
        }

        let mut rows = Vec::new();
        let mut rounds = 0;
        for (at, step) in &committed {
            match step {
                Step::Round(view) => {
                    rounds += 1;
                    let label = format!("Round {rounds} · {}", age(*at));
                    rows.push(Row::Divider(label, Style::new().gray().bold()));
                    RoundWalk::new(view, &columns, &mut rows).run();
                }
                Step::Lock(stamp) => {
                    let label = format!("Locked · {}", age(*at));
                    rows.push(Row::Divider(label, Style::new().magenta().bold()));
                    rows.push(Row::Events(vec![(0, stamp.to_string().magenta())]));
                }
            }
        }
        if let Some(view) = &live {
            let elapsed = Duration::from_secs(streaming.started_at.elapsed().as_secs());
            let label = format!(
                "Round {} · live for {}",
                rounds + 1,
                humantime::format_duration(elapsed)
            );
            rows.push(Row::Divider(label, Style::new().yellow().bold()));
            RoundWalk::new(view, &columns, &mut rows).run();
        }

        Self { agents, rows }
    }

    fn head(
        &self,
        shown: &[usize],
        widths: &[usize],
        hidden_left: usize,
        hidden_right: usize,
        more: Option<String>,
        width: usize,
    ) -> Vec<Line<'static>> {
        let mut names = Vec::new();
        let mut titles = Vec::new();
        for (i, (column, cell_width)) in shown.iter().zip(widths).enumerate() {
            if i > 0 {
                names.push(SEPARATOR.dark_gray());
                titles.push(SEPARATOR.dark_gray());
            }
            let agent = &self.agents[*column];
            let mut name = agent.name.clone();
            if i == 1 && hidden_left > 0 {
                name = format!("‹{hidden_left} {name}");
            }
            if i + 1 == shown.len() && i > 0 && hidden_right > 0 {
                name = format!("{name} {hidden_right}›");
            }
            let color = if *column == 0 {
                Color::Yellow
            } else {
                Color::Cyan
            };
            names.push(fit(&name, *cell_width).fg(color).bold());
            titles.push(fit(&agent.title, *cell_width).gray());
        }
        if let Some(more) = more {
            names.push(more.dark_gray());
        }
        vec![
            Line::from(names),
            Line::from(titles),
            Line::from("─".repeat(width).dark_gray()),
        ]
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
