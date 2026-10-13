use std::collections::{HashMap, HashSet, VecDeque};

use myte_dm::message::{AssistantContent, Message, UserContent};
use myte_dm::round::CommandRecord;
use myte_dm::session::{RoundEnd, SessionOp};
use myte_dm::tools::WorkerId;
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Style, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use crate::action::{Action, Select};
use crate::session::checkpoint::Node;
use crate::session::{Checkpoint, Transcript};
use crate::state::{AppData, Effect, ScrollState};
use crate::ui::{age, fit};

/// Display width of one agent column, the separator included.
const COLUMN_WIDTH: usize = 30;

const SEPARATOR: &str = " ┊ ";

/// Display width of one agent cell, without the separator.
const CELL_WIDTH: usize = COLUMN_WIDTH - 3;

/// Read-only table of the committed rounds of the active checkpoint.
/// Each row is an event, each column is an agent. The master column stays pinned,
/// Left and Right scroll the worker columns.
pub struct Timeline {
    scroll: ScrollState,
    first_worker: usize,
}

impl Default for Timeline {
    fn default() -> Self {
        Self {
            scroll: ScrollState::pager(),
            first_worker: 0,
        }
    }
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
        let table = Table::of(checkpoint);

        let fits = (area.width as usize).saturating_sub(CELL_WIDTH) / COLUMN_WIDTH + 1;
        let workers = table.agents.len() - 1;
        self.first_worker = self.first_worker.min(workers.saturating_sub(fits - 1));
        let mut shown = vec![0];
        shown.extend((1..=workers).skip(self.first_worker).take(fits - 1));

        let [head_area, body_area] =
            Layout::vertical([Constraint::Length(3), Constraint::Fill(1)]).areas(area);

        let hidden_left = self.first_worker;
        let hidden_right = workers - hidden_left - (shown.len() - 1);
        frame.render_widget(
            Paragraph::new(table.head(&shown, hidden_left, hidden_right, area.width as usize)),
            head_area,
        );

        let body = if table.rows.is_empty() {
            vec![Line::from(
                "No committed rounds in this checkpoint yet."
                    .dark_gray()
                    .italic(),
            )]
        } else {
            table
                .rows
                .iter()
                .map(|row| row.line(&shown, body_area.width as usize))
                .collect()
        };
        self.scroll.readjust(body_area.height, body.len() as u16);
        frame.render_widget(
            Paragraph::new(body).scroll((self.scroll.offset, 0)),
            body_area,
        );
    }
}

/// One agent column. The first column is the master.
struct Agent {
    name: String,
    title: String,
}

enum Row {
    /// Spans the full width, at the start of each node.
    Divider(String),
    /// Events of one moment, at most one per column.
    Events(Vec<(usize, Span<'static>)>),
}

impl Row {
    fn line(&self, shown: &[usize], width: usize) -> Line<'static> {
        match self {
            Row::Divider(label) => {
                let text = format!("── {label} ");
                let rest =
                    width.saturating_sub(unicode_width::UnicodeWidthStr::width(text.as_str()));
                Line::from(vec![text.gray().bold(), "─".repeat(rest).dark_gray()])
            }
            Row::Events(cells) => {
                let mut spans = Vec::new();
                for (i, column) in shown.iter().enumerate() {
                    if i > 0 {
                        spans.push(SEPARATOR.dark_gray());
                    }
                    let cell = cells
                        .iter()
                        .find(|(c, _)| c == column)
                        .map(|(_, span)| span);
                    spans.push(match cell {
                        Some(span) => Span::styled(fit(&span.content, CELL_WIDTH), span.style),
                        None => " ".repeat(CELL_WIDTH).into(),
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
    fn of(checkpoint: &Checkpoint) -> Self {
        let mut agents = vec![Agent {
            name: "Master".to_string(),
            title: String::new(),
        }];
        let mut columns = HashMap::new();
        for (id, run) in checkpoint.workers() {
            columns.insert(id.clone(), agents.len());
            agents.push(Agent {
                name: run.name.clone(),
                title: format!("{} [{id}]", run.title),
            });
        }

        let mut rows = Vec::new();
        for (index, node) in checkpoint.nodes.iter().enumerate() {
            rows.push(Row::Divider(format!(
                "Round {} · {}",
                index + 1,
                age(node.at)
            )));
            match &node.transcript {
                Some(transcript) => RoundWalk::new(transcript, &columns, &mut rows).run(node),
                None => rows.push(Row::Events(vec![(0, "✎ manual edit".blue())])),
            }
        }

        Self { agents, rows }
    }

    fn head(
        &self,
        shown: &[usize],
        hidden_left: usize,
        hidden_right: usize,
        width: usize,
    ) -> Vec<Line<'static>> {
        let mut names = Vec::new();
        let mut titles = Vec::new();
        for (i, column) in shown.iter().enumerate() {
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
            names.push(fit(&name, CELL_WIDTH).fg(color).bold());
            titles.push(fit(&agent.title, CELL_WIDTH).gray());
        }
        if shown.len() == 1 && hidden_right > 0 {
            names.push(format!("{SEPARATOR}{hidden_right} workers ›").dark_gray());
        }
        vec![
            Line::from(names),
            Line::from(titles),
            Line::from("─".repeat(width).dark_gray()),
        ]
    }
}

/// Builds the rows of one round. The transcript keeps no timestamps for events, so the walk
/// follows the tool calls of each agent in chat order. A worker call nests the rows of the
/// worker in place: the calling agent waits while its worker runs.
struct RoundWalk<'a> {
    transcript: &'a Transcript,
    columns: &'a HashMap<WorkerId, usize>,
    rows: &'a mut Vec<Row>,
    commands: HashMap<Option<WorkerId>, VecDeque<&'a CommandRecord>>,
    visited: HashSet<WorkerId>,
}

impl<'a> RoundWalk<'a> {
    fn new(
        transcript: &'a Transcript,
        columns: &'a HashMap<WorkerId, usize>,
        rows: &'a mut Vec<Row>,
    ) -> Self {
        let mut commands: HashMap<_, VecDeque<_>> = HashMap::new();
        for record in &transcript.commands {
            commands
                .entry(record.worker_id.clone())
                .or_default()
                .push_back(record);
        }
        Self {
            transcript,
            columns,
            rows,
            commands,
            visited: HashSet::new(),
        }
    }

    fn run(mut self, node: &Node) {
        let transcript = self.transcript;
        self.push(0, start_span(&transcript.chat));
        self.walk(None, &transcript.chat);

        for id in transcript.workers.keys() {
            if !self.visited.contains(id) {
                self.visit(id);
            }
        }
        let left = self
            .commands
            .values()
            .flatten()
            .map(|record| record.cmd_id.as_str())
            .collect::<HashSet<_>>();
        for record in transcript
            .commands
            .iter()
            .filter(|r| left.contains(r.cmd_id.as_str()))
        {
            let column = self.column(record.worker_id.as_ref());
            self.push(column, command_span(record));
        }

        if let Some(end) = &node.end {
            self.push(0, end_span(end));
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
        let transcript = self.transcript;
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
            let worker = transcript.workers.iter().find(|(id, run)| {
                !self.visited.contains(*id) && run.parent.as_ref() == agent && &run.name == name
            });
            match worker {
                Some((id, _)) => {
                    let id = id.clone();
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
        let transcript = self.transcript;
        if let Some(run) = transcript.workers.get(id) {
            self.walk(Some(id), &run.messages);
        }
        self.push(self.column(Some(id)), "■ end".dark_gray());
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
