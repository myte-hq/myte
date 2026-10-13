use std::collections::{BTreeSet, HashMap};

use myte_dm::message::{AssistantContent, Message, ToolResult, ToolResultContent, UserContent};
use myte_dm::session::{Awaiting, FailureCause, Reply};
use myte_dm::tools::WorkerId;
use ratatui::prelude::*;
use ratatui::text::ToSpan;
use ratatui::widgets::{Block, Borders, Paragraph};

use crate::action::{Action, Edit, Select};
use crate::state::{AppData, Effect, ScrollState, TextInputState};
use crate::ui::wrap::{bordered_lines, box_lines, wrap_and_tint};
use crate::ui::{MID_DOT, fit, markdown};

const TOOL_BORDER: Style = Style::new().fg(Color::Gray);
const TOOL_CONTENT: Style = Style::new().fg(Color::DarkGray);

#[derive(Default)]
pub struct MainChat {
    pub input: TextInputState,
    pub choice: ChoiceState,
    pub scroll: ScrollState,
}

/// Selection state for [`Awaiting::Choice`]. The rows are the choices,
/// then one submit row at index `count`.
#[derive(Debug, Default)]
pub struct ChoiceState {
    /// The highlighted row.
    cursor: usize,
    /// The selected choices. A single choice holds at most one.
    selected: BTreeSet<usize>,
}

impl ChoiceState {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    fn cursor(&self, count: usize) -> usize {
        self.cursor.min(count)
    }

    fn on_submit(&self, count: usize) -> bool {
        self.cursor(count) == count
    }

    fn step(&mut self, count: usize, down: bool) {
        let cursor = self.cursor(count);
        self.cursor = if down {
            (cursor + 1).min(count)
        } else {
            cursor.saturating_sub(1)
        };
    }

    /// Select or deselect the highlighted choice. In a single choice, a new
    /// selection replaces the old one and moves the cursor to the submit row.
    fn toggle(&mut self, count: usize, multiple_choice: bool) {
        let cursor = self.cursor(count);
        if cursor >= count || self.selected.remove(&cursor) {
            return;
        }
        if !multiple_choice {
            self.selected.clear();
            self.cursor = count;
        }
        self.selected.insert(cursor);
    }

    /// The selection, if it is a valid pick.
    fn picked(&self, count: usize, multiple_choice: bool) -> Option<Vec<usize>> {
        let picked: Vec<usize> = self
            .selected
            .iter()
            .copied()
            .filter(|i| *i < count)
            .collect();
        (multiple_choice || picked.len() == 1).then_some(picked)
    }
}

impl MainChat {
    pub fn on_action(&mut self, action: Action, data: &AppData) -> Option<Effect> {
        let awaiting = data.session.awaiting();
        if data.session.active_locked() {
            if let Action::Scroll(scroll) = action {
                self.scroll.process(scroll);
            }
            return None;
        }
        match action {
            Action::Submit => self.on_enter(awaiting),
            Action::Edit(Edit::Type(' '))
                if self.space_is_enter(awaiting, data.streaming.is_streaming()) =>
            {
                self.on_enter(awaiting)
            }
            Action::Edit(edit) if awaiting.accepts_text() => {
                self.input.process(edit);
                None
            }
            Action::Select(select) => {
                if let Awaiting::Choice { choices, .. } = awaiting {
                    match select {
                        Select::Up | Select::Prev => self.choice.step(choices.len(), false),
                        Select::Down | Select::Next => self.choice.step(choices.len(), true),
                        Select::Left | Select::Right => {}
                    }
                }
                None
            }
            Action::Scroll(scroll) => {
                self.scroll.process(scroll);
                None
            }
            _ => None,
        }
    }

    /// Typed text overrides the choice. Otherwise, Enter on a choice row
    /// toggles that choice, and Enter on the submit row sends the selection.
    fn on_enter(&mut self, awaiting: &Awaiting) -> Option<Effect> {
        if let Awaiting::Choice {
            choices,
            multiple_choice,
            ..
        } = awaiting
            && !self.overrides(awaiting)
            && !self.choice.on_submit(choices.len())
        {
            self.choice.toggle(choices.len(), *multiple_choice);
            return None;
        }
        self.reply(awaiting).map(Effect::SendReply)
    }

    /// What Enter does to the choice panel, for the hint bar. `None` if Enter
    /// does nothing to it.
    pub fn choice_enter(&self, awaiting: &Awaiting) -> Option<&'static str> {
        let Awaiting::Choice {
            choices,
            multiple_choice,
            ..
        } = awaiting
        else {
            return None;
        };
        let count = choices.len();
        let cursor = self.choice.cursor(count);
        if self.overrides(awaiting) {
            None
        } else if cursor < count {
            Some(if self.choice.selected.contains(&cursor) {
                "Clear"
            } else {
                "Choose"
            })
        } else {
            self.choice
                .picked(count, *multiple_choice)
                .map(|_| "Submit")
        }
    }

    /// `true` if Space acts as Enter: the choice panel shows and the input is
    /// empty.
    fn space_is_enter(&self, awaiting: &Awaiting, streaming: bool) -> bool {
        matches!(awaiting, Awaiting::Choice { .. }) && !streaming && self.input.text.is_empty()
    }

    /// `true` if the typed text is the reply, in place of the panel.
    fn overrides(&self, awaiting: &Awaiting) -> bool {
        !self.input.text.trim().is_empty() && awaiting.accepts_text()
    }

    /// The reply that a submit sends. Typed text is the manual override, where
    /// the `Awaiting` accepts it.
    fn reply(&self, awaiting: &Awaiting) -> Option<Reply> {
        if self.overrides(awaiting) {
            return Some(Reply::Message {
                text: self.input.text.trim().to_string(),
            });
        }
        match awaiting {
            Awaiting::Message | Awaiting::FollowUp | Awaiting::Nothing => None,
            Awaiting::Choice {
                choices,
                multiple_choice,
                ..
            } if !choices.is_empty() => self
                .choice
                .picked(choices.len(), *multiple_choice)
                .map(|picked| Reply::Choice { picked }),
            Awaiting::Choice { .. } => None,
            Awaiting::Commit { .. } => Some(Reply::Confirm),
            Awaiting::Kickoff { .. } | Awaiting::Recover { .. } => Some(Reply::Continue),
        }
    }

    pub fn render(&mut self, frame: &mut Frame, area: Rect, data: &AppData, focused: bool) {
        let awaiting = data.session.awaiting();
        let width = area.width as usize;
        let locked = data.session.active_locked();

        let panel = if locked {
            let stamp = data
                .session
                .active_checkpoint()
                .1
                .stamp()
                .unwrap_or_default();
            locked_lines(stamp, width)
        } else {
            awaiting_lines(
                awaiting,
                &self.choice,
                self.overrides(awaiting),
                data,
                width,
            )
        };
        let takes_text = !locked && awaiting.accepts_text();
        let input_lines = if takes_text {
            render_input_lines(&self.input.text, width)
        } else {
            Vec::new()
        };
        let input_height = if takes_text {
            input_lines.len() as u16 + 1
        } else {
            0
        };

        let [chat_area, panel_area, input_area] = Layout::new(
            Direction::Vertical,
            [
                Constraint::Fill(1),
                Constraint::Length(panel.len() as u16),
                Constraint::Length(input_height),
            ],
        )
        .areas(area);

        frame.render_widget(Paragraph::new(Text::from(panel)), panel_area);

        if takes_text {
            if focused {
                update_cursor_pos(frame, input_area, &input_lines);
            }
            let input_border_color = if focused && !data.streaming.is_streaming() {
                Color::Green
            } else {
                Color::Gray
            };
            frame.render_widget(
                build_input_field(input_lines, input_border_color),
                input_area,
            );
        }

        render_chat(
            &mut self.scroll,
            frame,
            chat_area.inner(Margin::new(1, 0)),
            data,
            None,
        )
    }
}

/// The panel that takes the place of the input on a locked checkpoint.
fn locked_lines(stamp: &str, width: usize) -> Vec<Line<'static>> {
    bordered_lines(
        Text::from(vec![
            Line::from(stamp.to_string().magenta()),
            Line::from(
                "This checkpoint is stamped. Its chat is read-only. Branch from it in the hub.",
            ),
        ]),
        width,
        Some(vec!["Locked".yellow().bold()]),
        Style::new().fg(Color::Gray),
        Style::default(),
    )
}

/// The panel above the input that shows what the next round accepts.
/// `Awaiting::Message` needs no panel. While a round streams, only the
/// recovery panel stays: the other panels answer a round that is in flight.
fn awaiting_lines(
    awaiting: &Awaiting,
    choice: &ChoiceState,
    overridden: bool,
    data: &AppData,
    width: usize,
) -> Vec<Line<'static>> {
    let streaming = data.streaming.is_streaming();
    let border = Style::new().fg(Color::Gray);
    let (label, body): (Vec<Span>, Text) = match awaiting {
        Awaiting::Message | Awaiting::Nothing => return Vec::new(),
        _ if streaming && !matches!(awaiting, Awaiting::Recover { .. }) => return Vec::new(),
        Awaiting::Choice {
            choices,
            multiple_choice,
            ..
        } => {
            let label = if *multiple_choice {
                "Pick any"
            } else {
                "Pick one"
            };
            (
                vec![label.cyan().bold()],
                Text::from(choice_lines(choices, *multiple_choice, choice, overridden)),
            )
        }
        Awaiting::Commit { action } => (
            vec!["Proposed action".green().bold()],
            Text::from(action.to_string()),
        ),
        Awaiting::Kickoff { context, message } => (
            vec!["Kickoff".magenta().bold()],
            kickoff_body(context, message.as_deref(), width),
        ),
        Awaiting::FollowUp => (
            vec!["Interrupted".yellow().bold()],
            Text::from("Your next message reaches the agent with a note about the interrupt."),
        ),
        Awaiting::Recover {
            failure,
            cause,
            failures,
            auto,
            ..
        } => {
            let state = match (streaming, auto, cause) {
                (true, ..) => format!("Recovering, try {failures}…").yellow(),
                (false, true, _) => "Waiting for a retry.".yellow(),
                (false, false, FailureCause::Setup) => {
                    "Check the provider settings, then retry.".red()
                }
                (false, false, _) => {
                    format!("Recovery stopped after {failures} failed rounds.").red()
                }
            };
            (
                vec!["Round failed".red().bold()],
                Text::from(vec![
                    Line::from(failure.clone()).fg(Color::Red),
                    Line::from(state),
                ]),
            )
        }
    };
    bordered_lines(body, width, Some(label), border, Style::default())
}

/// The rows of a choice panel. When typed text overrides the choice, all rows
/// are gray.
fn choice_lines(
    choices: &[String],
    multiple_choice: bool,
    choice: &ChoiceState,
    overridden: bool,
) -> Vec<Line<'static>> {
    let count = choices.len();
    let cursor = choice.cursor(count);
    let ready = choice.picked(count, multiple_choice).is_some();
    let pointer =
        |here: bool| Span::styled(if here { "› " } else { "  " }, Style::new().yellow().bold());

    let mut lines: Vec<Line> = choices
        .iter()
        .enumerate()
        .map(|(i, text)| {
            let here = i == cursor;
            let selected = choice.selected.contains(&i);
            let mark = match (multiple_choice, selected) {
                (true, true) => "[x] ",
                (true, false) => "[ ] ",
                (false, true) => "(•) ",
                (false, false) => "( ) ",
            };
            let style = if here {
                Style::new().bold()
            } else {
                Style::new()
            };
            Line::from(vec![
                pointer(here),
                Span::styled(mark, Style::new().cyan()),
                Span::styled(text.clone(), style),
            ])
        })
        .collect();

    let here = cursor == count;
    let style = match (ready, here) {
        (false, _) => Style::new().dark_gray(),
        (true, true) => Style::new().green().bold(),
        (true, false) => Style::new().green(),
    };
    lines.push(Line::from(vec![
        pointer(here),
        Span::styled("Submit", style),
    ]));

    if overridden {
        for span in lines.iter_mut().flat_map(|line| line.spans.iter_mut()) {
            span.style = Style::new().dark_gray();
        }
    }
    lines
}

/// The message of a kickoff, then a one-line preview of its context.
fn kickoff_body<'a>(context: &str, message: Option<&'a str>, width: usize) -> Text<'a> {
    let mut body = message.map(markdown::render).unwrap_or_default();
    let context = context.trim();
    if !context.is_empty() {
        if !body.lines.is_empty() {
            body.lines.push(Line::default());
        }
        let label = "Context: ";
        let room = width.saturating_sub(label.len() + 4);
        body.lines.push(Line::from(vec![
            label.gray().bold(),
            fit(context, room).dark_gray().italic(),
        ]));
    }
    if body.lines.is_empty() {
        body.lines.push(Line::from(
            "No message and no context.".dark_gray().italic(),
        ));
    }
    body
}

fn update_cursor_pos(frame: &mut Frame, input_area: Rect, input_lines: &[Line<'_>]) {
    let last_line_width = input_lines.last().map(|l| l.width()).unwrap_or(0);
    let cursor_y = input_area.y + input_area.height.saturating_sub(1);
    // The input block borders top and bottom only, so the cursor column
    // needs the pane offset, no border offset.
    frame.set_cursor_position((input_area.x + last_line_width as u16, cursor_y));
}

pub struct WorkerChat {
    pub target: WorkerId,
    pub scroll: ScrollState,
}

impl WorkerChat {
    pub fn new(target: WorkerId) -> Self {
        Self {
            target,
            scroll: ScrollState::default(),
        }
    }

    pub fn on_action(&mut self, action: Action) -> Option<Effect> {
        match action {
            Action::Scroll(scroll) => {
                self.scroll.process(scroll);
                None
            }
            _ => None,
        }
    }

    pub fn render(&mut self, frame: &mut Frame, area: Rect, data: &AppData) {
        render_chat(&mut self.scroll, frame, area, data, Some(&self.target))
    }
}

#[allow(clippy::too_many_arguments)]
fn render_chat(
    scroll: &mut ScrollState,
    frame: &mut Frame,
    area: Rect,
    data: &AppData,
    target: Option<&WorkerId>,
) {
    let stable_msgs = data.session.active_chat(target);
    let streaming_msgs = data.streaming.active_chat(target);

    let messages = stable_msgs.into_iter().chain(streaming_msgs.iter());
    let transcript = render_transcript(
        messages,
        data.show_tool_calls,
        data.show_reasoning,
        area.width.into(),
    );

    scroll.readjust(area.height, transcript.len() as u16);

    frame.render_widget(build_pane(transcript, scroll), area);
}

fn build_pane<'a>(transcript: Vec<Line<'a>>, scroll: &ScrollState) -> impl Widget {
    Paragraph::new(Text::from(transcript)).scroll((scroll.offset, 0))
}

fn render_transcript<'a>(
    messages: impl IntoIterator<Item = &'a Message>,
    show_tool_calls: bool,
    show_reasoning: bool,
    width: usize,
) -> Vec<Line<'a>> {
    let messages: Vec<&'a Message> = messages.into_iter().collect();

    struct CallView<'a> {
        result: Option<&'a ToolResult>,
    }

    let mut index: HashMap<&'a str, usize> = HashMap::new();
    let mut calls: Vec<CallView<'a>> = Vec::new();

    // Pass 1a: find and mark tool calls
    for &message in &messages {
        let Message::Assistant { content, .. } = message else {
            continue;
        };
        for item in content {
            let AssistantContent::ToolCall { tool_call } = item else {
                continue;
            };
            let slot = calls.len();
            index.insert(&tool_call.internal_call_id, slot);
            calls.push(CallView { result: None });
        }
    }

    // Pass 1b: find and mark tool results
    for &message in &messages {
        let Message::User { content, .. } = message else {
            continue;
        };
        for item in content {
            let UserContent::ToolResult { result } = item else {
                continue;
            };
            if let Some(&slot) = index.get(result.internal_call_id.as_str()) {
                calls[slot].result = Some(result);
            }
        }
    }

    // Pass 2: render messages
    let mut lines = Vec::new();
    for message in messages.into_iter() {
        match message {
            Message::System { content } => {
                if !lines.is_empty() {
                    lines.push(Line::default());
                }
                lines.extend(wrap_and_tint(
                    markdown::render(content),
                    width,
                    Style::default(),
                ));
            }
            Message::User { content } => {
                for item in content {
                    // A paired result renders next to its tool call.
                    // Only orphans (no call in this transcript) render here.
                    if let UserContent::ToolResult { result } = item
                        && index.contains_key(result.internal_call_id.as_str())
                    {
                        continue;
                    }

                    if !lines.is_empty() {
                        lines.push(Line::default());
                    }

                    match item {
                        UserContent::Text { text } => {
                            lines.extend(box_lines(
                                markdown::render(text),
                                width,
                                Style::default().bg(Color::Black),
                            ));
                        }
                        UserContent::Note { text } => lines.extend(note_lines(text, width)),
                        UserContent::ToolResult { result } => {
                            if show_tool_calls {
                                lines.extend(result_lines(result, width));
                            }
                        }
                    }
                }
            }
            Message::Assistant { content } => {
                for item in content {
                    if !lines.is_empty() {
                        lines.push(Line::default());
                    }
                    match item {
                        AssistantContent::Text { text } => {
                            lines.extend(wrap_and_tint(
                                markdown::render(text),
                                width,
                                Style::default(),
                            ));
                        }
                        AssistantContent::Reasoning { reasoning } => {
                            if show_reasoning {
                                if reasoning.redacted {
                                    lines.push(
                                        Line::from("<Redacted thinking>")
                                            .fg(Color::Magenta)
                                            .italic(),
                                    );
                                } else if reasoning.text.trim().is_empty() {
                                    lines.push(
                                        Line::from("<Empty thinking block>")
                                            .fg(Color::DarkGray)
                                            .italic(),
                                    );
                                } else {
                                    lines.extend(wrap_and_tint(
                                        markdown::render(&reasoning.text),
                                        width,
                                        Style::default().fg(Color::Gray).italic(),
                                    ));
                                }
                            } else {
                                lines.push(Line::from("Thinking…").fg(Color::DarkGray).italic());
                            }
                        }
                        AssistantContent::ToolCall { tool_call } => {
                            let result = index
                                .get(tool_call.internal_call_id.as_str())
                                .and_then(|&s| calls[s].result);

                            let errored = result.is_some_and(|r| r.is_error);
                            let status = if result.is_some() {
                                if errored {
                                    Span::styled("Failed", Color::Red).bold()
                                } else {
                                    Span::styled("Done", Color::DarkGray)
                                }
                            } else {
                                Span::styled("Running…", Color::Yellow).bold()
                            };

                            let name_style = if errored {
                                Style::new().fg(Color::Red).add_modifier(Modifier::BOLD)
                            } else {
                                Style::new().fg(Color::Green).add_modifier(Modifier::BOLD)
                            };

                            let label = vec![
                                "Tool call: ".gray().bold(),
                                Span::styled(tool_call.function.name.as_str(), name_style),
                                MID_DOT.to_span(),
                                status,
                            ];

                            if show_tool_calls {
                                lines.extend(bordered_lines(
                                    argument_text(&tool_call.function.arguments),
                                    width,
                                    Some(label),
                                    TOOL_BORDER,
                                    TOOL_CONTENT,
                                ));

                                // The result hugs its call: no blank line
                                // between the two frames.
                                if let Some(result) = result {
                                    lines.extend(result_lines(result, width));
                                }
                            } else {
                                // Keep showing a one-liner when show_tool_calls is off.
                                lines.push(Line::from(label))
                            }
                        }
                    }
                }
            }
        };
    }
    lines
}

/// An engine note: a bordered box with the `engine` label, apart from the text of the user.
fn note_lines(text: &str, width: usize) -> Vec<Line<'static>> {
    let border = Style::new().fg(Color::Magenta);
    bordered_lines(
        markdown::render(text),
        width,
        Some(vec![Span::styled("engine", border.bold())]),
        border,
        Style::new().italic().fg(Color::Gray),
    )
}

/// Bordered rendering of a tool result.
fn result_lines(result: &ToolResult, width: usize) -> Vec<Line<'static>> {
    let style = if result.is_error {
        Style::new().fg(Color::Red)
    } else {
        TOOL_BORDER
    };
    let mut lines = Vec::new();
    for item in &result.content {
        match item {
            ToolResultContent::Text { text } => {
                lines.extend(bordered_lines(
                    markdown::render(text),
                    width,
                    Some(vec![Span::styled("Result", style.bold())]),
                    style,
                    TOOL_CONTENT,
                ));
            }
        }
    }
    lines
}

/// Tool-call arguments as display text.
fn argument_text(args: &serde_json::Value) -> Text<'static> {
    match args {
        // Streaming case: arguments is the raw partial buffer wrapped as a
        // JSON string. Try to parse it as real JSON; if it parses, render
        // the parsed form. If not (partial), show the raw text so the user
        // sees live progress instead of an empty/escaped blob.
        serde_json::Value::String(s) => match serde_json::from_str::<serde_json::Value>(s) {
            Ok(parsed) => argument_text(&parsed),
            Err(_) => Text::raw(s.replace("\\n", "\n")),
        },
        serde_json::Value::Null => Text::default(),
        serde_json::Value::Object(map) if !map.is_empty() => Text::from(record_lines(map, 0)),
        // Scalars, arrays, and the empty object render as pretty JSON,
        // matching the frontend's top-level fallback.
        other => {
            Text::raw(serde_json::to_string_pretty(other).unwrap_or_else(|_| other.to_string()))
        }
    }
}

/// One `key:` row per entry, two columns of indent per nesting level
/// (the frontend's `pl-4`). Scalars ride on the key line; nested
/// records and multiline strings break to indented lines below.
fn record_lines(
    map: &serde_json::Map<String, serde_json::Value>,
    indent: usize,
) -> Vec<Line<'static>> {
    const KEY: Style = Style::new().add_modifier(Modifier::BOLD);
    let pad = "  ".repeat(indent);
    let mut out = Vec::new();

    for (key, value) in map {
        match value {
            serde_json::Value::Object(inner) => {
                out.push(Line::from(vec![
                    Span::raw(pad.clone()),
                    Span::styled(format!("{key}:"), KEY),
                ]));
                out.extend(record_lines(inner, indent + 1));
            }
            // A Line cannot hold '\n', so a multiline string splits:
            // head rides on the key row, body lines indent one level so
            // wrapped prose does not collide visually with sibling keys.
            serde_json::Value::String(s) if s.contains('\n') => {
                let mut parts = s.lines();
                out.push(Line::from(vec![
                    Span::raw(pad.clone()),
                    Span::styled(format!("{key}: "), KEY),
                    Span::raw(parts.next().unwrap_or_default().to_owned()),
                ]));
                let body_pad = "  ".repeat(indent + 1);
                out.extend(parts.map(|part| Line::from(format!("{body_pad}{part}"))));
            }
            scalar => out.push(Line::from(vec![
                Span::raw(pad.clone()),
                Span::styled(format!("{key}: "), KEY),
                scalar_span(scalar),
            ])),
        }
    }
    out
}

/// Scalar mapping of the frontend's `renderValue`: string -> raw,
/// number/bool -> String(v), null -> italic `null` (the `<em>`),
/// arrays and anything else -> compact JSON (the `.otherwise` arm).
fn scalar_span(value: &serde_json::Value) -> Span<'static> {
    match value {
        serde_json::Value::String(s) => Span::raw(s.clone()),
        serde_json::Value::Number(n) => Span::raw(n.to_string()),
        serde_json::Value::Bool(b) => Span::raw(b.to_string()),
        serde_json::Value::Null => {
            Span::styled("null", Style::new().add_modifier(Modifier::ITALIC))
        }
        other => Span::raw(serde_json::to_string(other).unwrap_or_else(|_| other.to_string())),
    }
}

fn render_input_lines(user_input: &str, width: usize) -> Vec<Line<'_>> {
    // Use split('\n') instead of Text::from (which calls str::lines()).
    // str::lines() drops a trailing newline, so the cursor would land on
    // the wrong line when user_input ends with '\n'.
    wrap_and_tint(
        Text::from(user_input.split('\n').map(Line::from).collect::<Vec<_>>()),
        width,
        Style::default(),
    )
}

fn build_input_field(input_lines: Vec<Line<'_>>, border_color: Color) -> impl Widget {
    Paragraph::new(Text::from(input_lines)).block(
        Block::new()
            .borders(Borders::TOP)
            .border_style(Style::default().fg(border_color)),
    )
}

#[cfg(test)]
mod reply_tests {
    use super::*;

    fn choice(multiple_choice: bool, allow_text_input: bool) -> Awaiting {
        Awaiting::Choice {
            choices: vec!["a".into(), "b".into(), "c".into()],
            multiple_choice,
            allow_text_input,
        }
    }

    fn typed(text: &str) -> MainChat {
        let mut chat = MainChat::default();
        chat.input.text = text.to_string();
        chat
    }

    fn recover() -> Awaiting {
        Awaiting::Message.next(&myte_dm::session::RoundEnd::Failed {
            message: "boom".to_string(),
            cause: myte_dm::session::FailureCause::Transient,
        })
    }

    fn press(chat: &mut MainChat, awaiting: &Awaiting, keys: &str) -> Option<Effect> {
        let mut effect = None;
        for key in keys.chars() {
            effect = None;
            match key {
                'j' => chat.choice.step(3, true),
                'k' => chat.choice.step(3, false),
                'e' => effect = chat.on_enter(awaiting),
                _ => unreachable!(),
            }
        }
        effect
    }

    fn sent(effect: Option<Effect>) -> Option<Vec<usize>> {
        match effect {
            Some(Effect::SendReply(Reply::Choice { picked })) => Some(picked),
            _ => None,
        }
    }

    #[test]
    fn single_choice_picks_with_two_presses() {
        let awaiting = choice(false, false);
        let mut chat = MainChat::default();
        assert!(press(&mut chat, &awaiting, "je").is_none());
        assert_eq!(sent(press(&mut chat, &awaiting, "e")), Some(vec![1]));
    }

    #[test]
    fn single_choice_replaces_the_selection() {
        let awaiting = choice(false, false);
        let mut chat = MainChat::default();
        press(&mut chat, &awaiting, "ekke");
        assert_eq!(sent(press(&mut chat, &awaiting, "e")), Some(vec![1]));
    }

    #[test]
    fn single_choice_deselect_keeps_the_cursor() {
        let awaiting = choice(false, false);
        let mut chat = MainChat::default();
        press(&mut chat, &awaiting, "ekkke");
        assert_eq!(chat.choice.cursor(3), 0);
        assert!(chat.reply(&awaiting).is_none());
    }

    #[test]
    fn multiple_choice_select_keeps_the_cursor() {
        let awaiting = choice(true, false);
        let mut chat = MainChat::default();
        press(&mut chat, &awaiting, "je");
        assert_eq!(chat.choice.cursor(3), 1);
    }

    #[test]
    fn single_choice_submit_without_a_selection_sends_nothing() {
        let awaiting = choice(false, false);
        let mut chat = MainChat::default();
        assert!(press(&mut chat, &awaiting, "jjje").is_none());
    }

    #[test]
    fn multiple_choice_sends_the_selection_in_order() {
        let awaiting = choice(true, false);
        let mut chat = MainChat::default();
        press(&mut chat, &awaiting, "jjekke");
        assert_eq!(sent(press(&mut chat, &awaiting, "jjje")), Some(vec![0, 2]));
    }

    #[test]
    fn multiple_choice_with_no_selection_sends_an_empty_pick() {
        let awaiting = choice(true, false);
        let mut chat = MainChat::default();
        assert_eq!(sent(press(&mut chat, &awaiting, "jjje")), Some(vec![]));
    }

    #[test]
    fn choice_enter_names_what_enter_does() {
        let awaiting = choice(false, true);
        let mut chat = MainChat::default();
        assert_eq!(chat.choice_enter(&awaiting), Some("Choose"));
        press(&mut chat, &awaiting, "jjj");
        assert_eq!(chat.choice_enter(&awaiting), None);
        press(&mut chat, &awaiting, "kke");
        assert_eq!(chat.choice_enter(&awaiting), Some("Submit"));
        press(&mut chat, &awaiting, "kk");
        assert_eq!(chat.choice_enter(&awaiting), Some("Clear"));
        chat.input.text = "my own idea".into();
        assert_eq!(chat.choice_enter(&awaiting), None);
    }

    #[test]
    fn space_is_enter_only_on_a_shown_panel_with_empty_input() {
        let awaiting = choice(false, true);
        assert!(MainChat::default().space_is_enter(&awaiting, false));
        assert!(!MainChat::default().space_is_enter(&awaiting, true));
        assert!(!MainChat::default().space_is_enter(&Awaiting::Message, false));
        assert!(!typed("a").space_is_enter(&awaiting, false));
    }

    #[test]
    fn typed_text_sends_from_any_row() {
        let awaiting = choice(true, true);
        let mut chat = typed("my own idea");
        assert!(matches!(
            press(&mut chat, &awaiting, "e"),
            Some(Effect::SendReply(Reply::Message { .. }))
        ));
    }

    #[test]
    fn typed_text_overrides_only_where_allowed() {
        assert!(matches!(
            typed("my own idea").reply(&choice(false, true)),
            Some(Reply::Message { .. })
        ));
        assert!(typed("my own idea").reply(&choice(false, false)).is_none());
    }

    #[test]
    fn message_needs_text() {
        assert!(MainChat::default().reply(&Awaiting::Message).is_none());
        assert!(typed("   ").reply(&Awaiting::Message).is_none());
    }

    #[test]
    fn kickoff_and_recover_continue() {
        let kickoff = Awaiting::Kickoff {
            context: String::new(),
            message: Some("The gate.".into()),
        };
        let recover = recover();
        assert!(matches!(typed("x").reply(&kickoff), Some(Reply::Continue)));
        assert!(matches!(
            MainChat::default().reply(&recover),
            Some(Reply::Continue)
        ));
    }

    #[test]
    fn every_reply_is_accepted_by_its_awaiting() {
        let awaitings = [
            Awaiting::Message,
            Awaiting::FollowUp,
            choice(false, false),
            choice(true, true),
            Awaiting::Kickoff {
                context: "c".into(),
                message: None,
            },
            recover(),
            Awaiting::Nothing,
        ];
        for awaiting in &awaitings {
            for chat in [MainChat::default(), typed("text")] {
                if let Some(reply) = chat.reply(awaiting) {
                    assert!(awaiting.accepts(&reply), "{awaiting:?} rejects {reply:?}");
                }
            }
        }
    }
}
