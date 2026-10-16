use myte_core::icons;
use std::collections::{BTreeSet, HashMap};

use myte_dm::session::{Author, Awaiting, FailureCause, Reply};
use myte_dm::tools::WorkerId;
use ratatui::prelude::*;
use ratatui::widgets::{Block, Borders, Paragraph};

use crate::action::{Action, Edit, Scroll, Select};
use crate::components::find::FindView;
use crate::components::transcript::TranscriptView;
use crate::pane::status::{JUMP_ACTION, JUMP_KEY};
use crate::session::CheckpointId;
use crate::state::{AppData, Effect, TextInputState};
use crate::ui::wrap::{bordered_inner, bordered_lines, wrap_and_tint};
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

    pub fn draft(&self, checkpoint: &CheckpointId) -> Option<&Draft> {
        self.drafts.get(checkpoint)
    }

    pub fn draft_mut(&mut self, checkpoint: &CheckpointId) -> &mut Draft {
        self.drafts.entry(checkpoint.clone()).or_default()
    }

    pub fn forget(&mut self, checkpoint: &CheckpointId) {
        self.drafts.remove(checkpoint);
    }

    #[cfg(test)]
    pub fn transcript(&self) -> &TranscriptView {
        &self.transcript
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
        if let Some(scroll) = key_scroll(&action, awaiting, read_only) {
            self.transcript.on_scroll(scroll);
            return None;
        }
        if read_only {
            return None;
        }
        let draft = self.draft_mut(anchor);
        match action {
            Action::Submit => draft.on_enter(awaiting),
            Action::Edit(Edit::Type(' '))
                if draft.space_is_enter(awaiting, data.streaming.is_streaming()) =>
            {
                draft.on_enter(awaiting)
            }
            Action::Edit(edit) if awaiting.accepts_text() => {
                draft.input.process(edit);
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
            Awaiting::Kickoff { .. } | Awaiting::Recover { .. } => Some(Reply::Continue),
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
        let takes_text = !locked && awaiting.accepts_text();
        let input_lines = if takes_text {
            render_input_lines(&draft.input.text, width)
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
                INTERACTIVE
            } else {
                Color::Gray
            };
            frame.render_widget(
                build_input_field(input_lines, input_border_color),
                input_area,
            );
        }

        self.transcript
            .render(frame, chat_area.inner(Margin::new(1, 0)), data, anchor)
    }
}

/// The panel that takes the place of the input on a locked checkpoint.
/// With `jump`, it names the key to the chat of the cursor.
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
        JUMP_KEY.green(),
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
        Awaiting::Commit { action } => (
            vec!["Proposed action".green().bold()],
            Text::from(action.to_string()),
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

fn update_cursor_pos(frame: &mut Frame, input_area: Rect, input_lines: &[Line<'_>]) {
    let last_line_width = input_lines.last().map(|l| l.width()).unwrap_or(0);
    let cursor_y = input_area.y + input_area.height.saturating_sub(1);
    // The input block borders top and bottom only, so the cursor column
    // needs the pane offset, no border offset.
    frame.set_cursor_position((input_area.x + last_line_width as u16, cursor_y));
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

    pub fn on_action(&mut self, action: Action) -> Option<Effect> {
        if self.find.is_open() {
            return self.find.on_action(action);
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

    fn choice(multiple_choice: bool) -> Awaiting {
        Awaiting::Choice {
            choices: vec!["a".into(), "b".into(), "c".into()],
            multiple_choice,
        }
    }

    fn typed(text: &str) -> Draft {
        let mut chat = Draft::default();
        chat.input.text = text.to_string();
        chat
    }

    fn recover() -> Awaiting {
        Awaiting::Message.next(&myte_dm::session::RoundEnd::Failed {
            message: "boom".to_string(),
            cause: myte_dm::session::FailureCause::Transient,
        })
    }

    fn press(chat: &mut Draft, awaiting: &Awaiting, keys: &str) -> Option<Effect> {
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
        let awaiting = choice(false);
        let mut chat = Draft::default();
        assert!(press(&mut chat, &awaiting, "je").is_none());
        assert_eq!(sent(press(&mut chat, &awaiting, "e")), Some(vec![1]));
    }

    #[test]
    fn single_choice_replaces_the_selection() {
        let awaiting = choice(false);
        let mut chat = Draft::default();
        press(&mut chat, &awaiting, "ekke");
        assert_eq!(sent(press(&mut chat, &awaiting, "e")), Some(vec![1]));
    }

    #[test]
    fn single_choice_deselect_keeps_the_cursor() {
        let awaiting = choice(false);
        let mut chat = Draft::default();
        press(&mut chat, &awaiting, "ekkke");
        assert_eq!(chat.choice.cursor(3), 0);
        assert!(chat.reply(&awaiting).is_none());
    }

    #[test]
    fn multiple_choice_select_keeps_the_cursor() {
        let awaiting = choice(true);
        let mut chat = Draft::default();
        press(&mut chat, &awaiting, "je");
        assert_eq!(chat.choice.cursor(3), 1);
    }

    #[test]
    fn single_choice_submit_without_a_selection_sends_nothing() {
        let awaiting = choice(false);
        let mut chat = Draft::default();
        assert!(press(&mut chat, &awaiting, "jjje").is_none());
    }

    #[test]
    fn multiple_choice_sends_the_selection_in_order() {
        let awaiting = choice(true);
        let mut chat = Draft::default();
        press(&mut chat, &awaiting, "jjekke");
        assert_eq!(sent(press(&mut chat, &awaiting, "jjje")), Some(vec![0, 2]));
    }

    #[test]
    fn multiple_choice_with_no_selection_sends_an_empty_pick() {
        let awaiting = choice(true);
        let mut chat = Draft::default();
        assert_eq!(sent(press(&mut chat, &awaiting, "jjje")), Some(vec![]));
    }

    #[test]
    fn choice_enter_names_what_enter_does() {
        let awaiting = choice(false);
        let mut chat = Draft::default();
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
        let awaiting = choice(false);
        assert!(Draft::default().space_is_enter(&awaiting, false));
        assert!(!Draft::default().space_is_enter(&awaiting, true));
        assert!(!Draft::default().space_is_enter(&Awaiting::Message, false));
        assert!(!typed("a").space_is_enter(&awaiting, false));
    }

    #[test]
    fn typed_text_sends_from_any_row() {
        let awaiting = choice(true);
        let mut chat = typed("my own idea");
        assert!(matches!(
            press(&mut chat, &awaiting, "e"),
            Some(Effect::SendReply(Reply::Message { .. }))
        ));
    }

    #[test]
    fn typed_text_overrides_a_choice() {
        assert!(matches!(
            typed("my own idea").reply(&choice(false)),
            Some(Reply::Message { .. })
        ));
    }

    #[test]
    fn message_needs_text() {
        assert!(Draft::default().reply(&Awaiting::Message).is_none());
        assert!(typed("   ").reply(&Awaiting::Message).is_none());
    }

    #[test]
    fn recover_continues_even_with_typed_text() {
        assert!(matches!(
            typed("x").reply(&recover()),
            Some(Reply::Continue)
        ));
        assert!(matches!(
            Draft::default().reply(&recover()),
            Some(Reply::Continue)
        ));
    }

    #[test]
    fn typed_text_overrides_a_kickoff() {
        let kickoff = Awaiting::Kickoff {
            context: String::new(),
            message: Some("The gate.".into()),
            author: Author::User,
        };
        assert!(matches!(
            typed(" We sneak in. ").reply(&kickoff),
            Some(Reply::Message { text }) if text == "We sneak in."
        ));
        assert!(matches!(
            Draft::default().reply(&kickoff),
            Some(Reply::Continue)
        ));
    }

    #[test]
    fn every_reply_is_accepted_by_its_awaiting() {
        let awaitings = [
            Awaiting::Message,
            Awaiting::FollowUp,
            choice(false),
            choice(true),
            Awaiting::Kickoff {
                context: "c".into(),
                message: None,
                author: Author::User,
            },
            recover(),
            Awaiting::Nothing,
        ];
        for awaiting in &awaitings {
            for chat in [Draft::default(), typed("text")] {
                if let Some(reply) = chat.reply(awaiting) {
                    assert!(awaiting.accepts(&reply), "{awaiting:?} rejects {reply:?}");
                }
            }
        }
    }

    #[test]
    fn plain_keys_scroll_only_where_nothing_takes_them() {
        let j = Action::Edit(Edit::Type('j'));
        let down = Action::Select(Select::Down);
        let scrolls = |action: &Action, awaiting: &Awaiting, locked: bool| {
            matches!(
                key_scroll(action, awaiting, locked),
                Some(Scroll::LineDown | Scroll::WheelDown)
            )
        };
        assert!(!scrolls(&j, &Awaiting::Message, false));
        assert!(!scrolls(&j, &choice(false), false));
        assert!(!scrolls(&down, &choice(false), false));
        assert!(scrolls(&down, &recover(), false));
        assert!(scrolls(&j, &Awaiting::Message, true));
        assert!(scrolls(&down, &Awaiting::Message, true));
    }

    fn label_text(spans: Vec<Span<'static>>) -> String {
        spans.iter().map(|span| span.content.as_ref()).collect()
    }

    #[test]
    fn the_kickoff_label_names_the_author_of_the_sent_message() {
        let persona = Author::Persona {
            name: "Lore Master".into(),
        };
        assert_eq!(
            label_text(kickoff_label(&persona, true, false)),
            "Kickoff · Lore Master"
        );
        assert_eq!(
            label_text(kickoff_label(&persona, true, true)),
            "Kickoff · the user"
        );
        assert_eq!(label_text(kickoff_label(&persona, false, false)), "Kickoff");
    }
}
