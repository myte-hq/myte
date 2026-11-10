use myte_core::icons;
use std::collections::{BTreeSet, HashMap};
use std::ops::Range;

use myte_dm::session::{Author, Awaiting, FailureCause, GameMode, PLAY_MESSAGE_CAP, Reply};
use myte_dm::tools::WorkerId;
use ratatui::prelude::*;
use ratatui::widgets::{Block, Borders, Paragraph};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use crate::action::{Action, Caret, Edit, Scroll, Select};
use crate::components::find::FindView;
use crate::components::transcript::{ChapterTarget, TranscriptView};
use crate::pane::Pane;
use crate::pane::status::{JUMP_ACTION, status};
use crate::session::CheckpointId;
use crate::state::{AppData, Effect, TextInputState};
use crate::ui::wrap::{bordered_inner, bordered_lines};
use crate::ui::{COLUMN_WIDTH, INTERACTIVE, MID_DOT, column, fit, markdown};

pub struct MainChat {
    /// The draft of each checkpoint. Each chat keeps its own until a round sends it.
    drafts: HashMap<CheckpointId, Draft>,
    transcript: TranscriptView,
    /// Covers the chat while open, and takes all its input.
    pub find: FindView,
}

impl Default for MainChat {
    fn default() -> Self {
        Self {
            drafts: HashMap::new(),
            transcript: TranscriptView::new(None),
            find: FindView::new(None),
        }
    }
}

/// What the user prepares in the chat of one checkpoint: typed text and a choice selection.
#[derive(Debug, Default)]
pub struct Draft {
    pub input: TextInputState,
    pub choice: ChoiceState,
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
    /// Start at the bottom.
    pub fn on_show(&mut self) {
        self.transcript.on_show();
    }

    /// Open at `target` at the next render.
    pub fn open_at(&mut self, target: ChapterTarget) {
        self.transcript.open_at(target);
    }

    /// Fold the revealed block again.
    pub fn clear_reveal(&mut self) {
        self.transcript.clear_reveal();
    }

    pub fn draft(&self, checkpoint: &CheckpointId) -> Option<&Draft> {
        self.drafts.get(checkpoint)
    }

    pub fn draft_mut(&mut self, checkpoint: &CheckpointId) -> &mut Draft {
        self.drafts.entry(checkpoint.clone()).or_default()
    }

    pub fn forget(&mut self, checkpoint: &CheckpointId) {
        self.drafts.remove(checkpoint);
    }

    pub fn on_action(
        &mut self,
        action: Action,
        data: &AppData,
        anchor: &CheckpointId,
    ) -> Option<Effect> {
        if self.find.is_open() {
            return self.find.on_action(action);
        }
        let awaiting = data.session.awaiting_at(anchor);
        let read_only = data.session.is_locked(anchor);
        let choosing = !read_only
            && matches!(awaiting, Awaiting::Choice { .. })
            && !self
                .drafts
                .get(anchor)
                .is_some_and(|d| d.overrides(awaiting));
        if !choosing
            && let Some(forward) = chapter_step(&action)
            && self.transcript.step_chapter(forward)
        {
            return None;
        }
        if let Some(scroll) = key_scroll(&action, awaiting, read_only) {
            self.transcript.on_scroll(scroll);
            return None;
        }
        if read_only {
            return match action {
                Action::Submit => status(&Pane::Chat(anchor.clone()), &data.session)
                    .into_jump()
                    .map(Effect::Show),
                _ => None,
            };
        }
        let takes_text = data.session.takes_text(anchor);
        let cap = text_cap(data, anchor);
        let draft = self.draft_mut(anchor);
        match action {
            Action::Submit => draft.on_enter(awaiting),
            Action::Edit(Edit::Type(' '))
                if draft.space_is_enter(awaiting, data.streaming.is_streaming()) =>
            {
                draft.on_enter(awaiting)
            }
            Action::Edit(edit) if takes_text => {
                draft.input.process_capped(edit, cap);
                None
            }
            Action::Caret(caret) if takes_text => {
                draft.input.move_caret(caret);
                None
            }
            Action::Select(Select::Left) if takes_text => {
                draft.input.move_caret(Caret::Left);
                None
            }
            Action::Select(Select::Right) if takes_text => {
                draft.input.move_caret(Caret::Right);
                None
            }
            Action::Select(select) => {
                if let Awaiting::Choice { choices, .. } = awaiting {
                    match select {
                        Select::Up | Select::Prev => draft.choice.step(choices.len(), false),
                        Select::Down | Select::Next => draft.choice.step(choices.len(), true),
                        Select::Left | Select::Right => {}
                    }
                }
                None
            }
            _ => None,
        }
    }
}

impl Draft {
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
            Awaiting::Kickoff { .. } | Awaiting::Recover { .. } | Awaiting::Resolve { .. } => {
                Some(Reply::Continue)
            }
        }
    }
}

impl MainChat {
    pub fn render(
        &mut self,
        frame: &mut Frame,
        area: Rect,
        data: &AppData,
        anchor: &CheckpointId,
        focused: bool,
    ) {
        if self.find.is_open() {
            let area = area.inner(Margin::new(1, 0));
            self.find
                .render(frame, area, data, anchor, &mut self.transcript, focused);
            return;
        }
        let area = column(area, COLUMN_WIDTH);
        let awaiting = data.session.awaiting_at(anchor);
        let width = area.width as usize;
        let locked = data.session.is_locked(anchor);
        let active = data.session.cursor == *anchor;
        let empty = Draft::default();
        let draft = self.drafts.get(anchor).unwrap_or(&empty);

        let panel = if locked {
            let stamp = (data.session.tree.get(anchor))
                .and_then(|checkpoint| checkpoint.stamp())
                .unwrap_or_default();
            locked_lines(stamp, !active, width)
        } else {
            let live = active && data.streaming.is_streaming();
            awaiting_lines(
                awaiting,
                &draft.choice,
                draft.overrides(awaiting),
                live,
                width,
            )
        };
        let takes_text = !locked && data.session.takes_text(anchor);
        let counter = text_cap(data, anchor)
            .map(|cap| format!(" {}/{cap} ", draft.input.text.chars().count()));
        let (input_lines, input_cursor) = if takes_text {
            wrap_input(&draft.input, width)
        } else {
            (Vec::new(), (0, 0))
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
                update_cursor_pos(frame, input_area, input_cursor);
            }
            let input_border_color = if focused && !data.streaming.is_streaming() {
                INTERACTIVE
            } else {
                Color::Gray
            };
            frame.render_widget(
                build_input_field(input_lines, input_border_color, counter),
                input_area,
            );
        }

        self.transcript
            .render(frame, chat_area.inner(Margin::new(1, 0)), data, anchor)
    }
}

/// The panel that takes the place of the input on a locked checkpoint.
/// With `jump`, it names the key to the chat of the cursor: Enter, as Ctrl+G does.
fn locked_lines(stamp: &str, jump: bool, width: usize) -> Vec<Line<'static>> {
    let mut lines = vec![
        Line::from(stamp.to_string().magenta()),
        Line::from(
            "This checkpoint is locked. Its chat is read-only. Press c in the hub to branch from it.",
        ),
    ];
    lines.extend(jump.then(jump_line));
    bordered_lines(
        Text::from(lines),
        width,
        Some(vec!["Locked".yellow().bold()]),
        Style::new().fg(Color::Gray),
        Style::default(),
    )
}

fn jump_line() -> Line<'static> {
    Line::from(vec![
        "Enter".green(),
        ": ".gray(),
        JUMP_ACTION.bold(),
        " chat".bold(),
    ])
}

/// The panel above the input that shows what the next round accepts.
/// `Awaiting::Message` needs no panel. While a round streams on this checkpoint (`streaming`),
/// only the recovery panel stays: the other panels answer a round that is in flight.
/// A locked checkpoint shows [`locked_lines`] instead. So `Awaiting::Nothing` here is a
/// closed checkpoint whose branches are gone: undo opens it again.
fn awaiting_lines(
    awaiting: &Awaiting,
    choice: &ChoiceState,
    overridden: bool,
    streaming: bool,
    width: usize,
) -> Vec<Line<'static>> {
    let border = Style::new().fg(Color::Gray);
    let (label, body): (Vec<Span>, Text) = match awaiting {
        Awaiting::Message => return Vec::new(),
        _ if streaming && !matches!(awaiting, Awaiting::Recover { .. }) => return Vec::new(),
        Awaiting::Nothing => (
            vec!["Closed".yellow().bold()],
            Text::from(vec![
                Line::from("This checkpoint has no branches left, but it takes no input."),
                Line::from(vec![
                    "Press ".into(),
                    "Ctrl+Z".green(),
                    " to undo its lock and the round that closed it. \
                     Or press c in the hub to branch again."
                        .into(),
                ]),
            ]),
        ),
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
        Awaiting::Commit { proposal } => (
            vec!["Proposed action".green().bold()],
            Text::from(format!(
                "{} {}\nConfirm to hand it to the Dungeon Master, or write to discuss it.",
                proposal.action.action.icon(),
                proposal.text
            )),
        ),
        Awaiting::Resolve { proposal } => (
            vec!["Dungeon Master".red().bold()],
            Text::from(match proposal {
                Some(proposal) => format!(
                    "Resolves: {}\nPress Enter to continue the turn. The Dungeon Master takes no text.",
                    proposal.text
                ),
                None => "Plays the world turn. Press Enter to continue. The Dungeon Master takes no text."
                    .to_string(),
            }),
        ),
        Awaiting::Kickoff {
            context,
            message,
            author,
            ..
        } => (
            kickoff_label(author, message.is_some(), overridden),
            kickoff_body(context, message.as_deref(), overridden, width),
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
    let pointer = |here: bool| {
        Span::styled(
            if here {
                format!("{} ", icons::cursor())
            } else {
                "  ".to_string()
            },
            Style::new().yellow().bold(),
        )
    };

    let mut lines: Vec<Line> = choices
        .iter()
        .enumerate()
        .map(|(i, text)| {
            let here = i == cursor;
            let selected = choice.selected.contains(&i);
            let mark = match (multiple_choice, selected) {
                (true, true) => "[x] ".to_string(),
                (true, false) => "[ ] ".to_string(),
                (false, true) => format!("({}) ", icons::dot()),
                (false, false) => "( ) ".to_string(),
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

/// The label of a kickoff panel, with the author of the message that the round sends.
/// While typed text overrides the message, the author is the user.
fn kickoff_label(author: &Author, has_message: bool, overridden: bool) -> Vec<Span<'static>> {
    let author = match (overridden, has_message) {
        (true, _) => Some(&Author::User),
        (false, true) => Some(author),
        (false, false) => None,
    };
    let mut label = vec!["Kickoff".magenta().bold()];
    if let Some(author) = author {
        label.push(MID_DOT.into());
        label.push(author.to_string().gray());
    }
    label
}

/// The message of a kickoff, then a one-line preview of its context. When typed text
/// overrides the message, all rows are gray.
fn kickoff_body<'a>(
    context: &str,
    message: Option<&'a str>,
    overridden: bool,
    width: usize,
) -> Text<'a> {
    let mut body = message
        .map(|message| {
            Text::from(markdown::wrapped(
                message,
                bordered_inner(width),
                Style::default(),
            ))
        })
        .unwrap_or_default();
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
    if overridden {
        for span in body.lines.iter_mut().flat_map(|line| line.spans.iter_mut()) {
            span.style = Style::new().dark_gray();
        }
    }
    body
}

/// Put the terminal cursor at `(column, row)` of the input text. Whitespace
/// past the right edge hangs off the row, so the column clamps to the edge.
fn update_cursor_pos(frame: &mut Frame, input_area: Rect, (column, row): (usize, usize)) {
    let column = column.min(input_area.width as usize) as u16;
    frame.set_cursor_position((input_area.x + column, input_area.y + 1 + row as u16));
}

/// `Some(forward)` for the actions that hop one chapter in a chat.
fn chapter_step(action: &Action) -> Option<bool> {
    match action {
        Action::Select(Select::Next) => Some(true),
        Action::Select(Select::Prev) => Some(false),
        _ => None,
    }
}

/// The scroll of `action` in the main chat. A text input keeps the plain keys, and a
/// choice list keeps Up/Down and Prev/Next. A read-only chat is a pager.
fn key_scroll(action: &Action, awaiting: &Awaiting, read_only: bool) -> Option<Scroll> {
    match awaiting {
        _ if read_only => action.pager_scroll(),
        _ if awaiting.accepts_text() => match action {
            Action::Scroll(scroll) => Some(scroll.clone()),
            _ => None,
        },
        _ => action.pager_scroll(),
    }
}

pub struct WorkerChat {
    transcript: TranscriptView,
    /// Covers the chat while open, and takes all its input.
    pub find: FindView,
}

impl WorkerChat {
    pub fn new(target: WorkerId) -> Self {
        Self {
            transcript: TranscriptView::new(Some(target.clone())),
            find: FindView::new(Some(target)),
        }
    }

    /// Start at the bottom.
    pub fn on_show(&mut self) {
        self.transcript.on_show();
    }

    /// Open at `target` at the next render.
    pub fn open_at(&mut self, target: ChapterTarget) {
        self.transcript.open_at(target);
    }

    /// Fold the revealed block again.
    pub fn clear_reveal(&mut self) {
        self.transcript.clear_reveal();
    }

    pub fn on_action(&mut self, action: Action) -> Option<Effect> {
        if self.find.is_open() {
            return self.find.on_action(action);
        }
        if let Some(forward) = chapter_step(&action)
            && self.transcript.step_chapter(forward)
        {
            return None;
        }
        if let Some(scroll) = action.pager_scroll() {
            self.transcript.on_scroll(scroll);
        }
        None
    }

    pub fn render(
        &mut self,
        frame: &mut Frame,
        area: Rect,
        data: &AppData,
        anchor: &CheckpointId,
        focused: bool,
    ) {
        let area = area.inner(Margin::new(1, 0));
        if self.find.is_open() {
            self.find
                .render(frame, area, data, anchor, &mut self.transcript, focused);
        } else {
            self.transcript.render(frame, area, data, anchor)
        }
    }
}

/// The input text wrapped to `width`, and the `(column, row)` of its cursor.
/// Each row is a byte range of the text, so the cursor maps to one row: the
/// last row that starts at or before it.
fn wrap_input(input: &TextInputState, width: usize) -> (Vec<Line<'_>>, (usize, usize)) {
    let text = input.text.as_str();
    let mut rows = Vec::new();
    let mut start = 0;
    for line in text.split('\n') {
        wrap_input_line(line, start, width.max(1), &mut rows);
        start += line.len() + 1;
    }
    let cursor = input.cursor();
    let row = rows.iter().rposition(|r| r.start <= cursor).unwrap_or(0);
    let column = text[rows[row].start..cursor].width();
    let lines = rows.into_iter().map(|r| Line::from(&text[r])).collect();
    (lines, (column, row))
}

/// Greedy word wrap of one line that starts at byte `offset` of the text. Whitespace
/// hangs off the end of its row. A word wider than `width` splits at the edge.
fn wrap_input_line(line: &str, offset: usize, width: usize, rows: &mut Vec<Range<usize>>) {
    let mut row_start = 0;
    let mut row_width = 0;
    let mut word_start = None;
    for (i, c) in line.char_indices() {
        let char_width = c.width().unwrap_or(0);
        if c.is_whitespace() {
            word_start = None;
            row_width += char_width;
            continue;
        }
        let word = *word_start.get_or_insert(i);
        if row_width + char_width > width && i > row_start {
            let cut = if word > row_start { word } else { i };
            rows.push(offset + row_start..offset + cut);
            row_start = cut;
            row_width = line[cut..i].width();
        }
        row_width += char_width;
    }
    rows.push(offset + row_start..offset + line.len());
}

fn build_input_field(
    input_lines: Vec<Line<'_>>,
    border_color: Color,
    counter: Option<String>,
) -> impl Widget {
    let mut block = Block::new()
        .borders(Borders::TOP)
        .border_style(Style::default().fg(border_color));
    if let Some(counter) = counter {
        block = block.title_top(Line::from(counter.gray()).right_aligned());
    }
    Paragraph::new(Text::from(input_lines)).block(block)
}

/// The cap on typed text of a checkpoint: [`PLAY_MESSAGE_CAP`] in play mode, else none.
fn text_cap(data: &AppData, anchor: &CheckpointId) -> Option<usize> {
    let checkpoint = data.session.tree.get(anchor)?;
    matches!(checkpoint.mode, GameMode::Play).then_some(PLAY_MESSAGE_CAP)
}
