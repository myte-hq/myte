//! The popup that creates a branch of the viewed checkpoint, in two steps:
//!
//! 1. Pick the game mode of the branch.
//! 2. Write the stamp. It describes the current checkpoint, which then locks.
//!
//! A locked checkpoint has its stamp already, so step one creates the branch.
//! The branch kicks off with the last reply of the current checkpoint as context, and with
//! [`crate::session::BRANCH_KICKOFF`] as the message.

use myte_dm::session::GameMode;
use ratatui::prelude::*;
use ratatui::widgets::{Block, BorderType, Borders, Clear, Paragraph, Wrap};

use crate::action::{Action, Edit, Select};
use crate::state::{Effect, TextInputState};
use crate::ui::wrap::wrap_and_tint;
use crate::ui::{INTERACTIVE, draw_lines};

const WIDTH: u16 = 64;

/// The indent of a mode description below its name.
const INDENT: &str = "    ";

const MODES: [GameMode; 3] = [GameMode::Edit, GameMode::Play, GameMode::Debug];

pub struct CreateBranch {
    mode: GameMode,
    stamp: TextInputState,
    step: Step,
    /// The stamp of the active checkpoint, when it is locked already.
    locked: Option<String>,
    /// True after a submit with no stamp.
    stamp_missing: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    Mode,
    Stamp,
}

impl CreateBranch {
    /// `stamp` is the stamp of the active checkpoint, when it is locked.
    pub fn new(mode: GameMode, stamp: Option<&str>) -> Self {
        Self {
            mode,
            stamp: TextInputState::new(),
            step: Step::Mode,
            locked: stamp.map(str::to_string),
            stamp_missing: false,
        }
    }

    /// True on the stamp step. Esc goes back to the mode step from there.
    pub fn is_stamp_step(&self) -> bool {
        self.step == Step::Stamp
    }

    /// What Enter does: go to the stamp step, or create the branch.
    pub fn enter_hint(&self) -> &'static str {
        match (self.step, &self.locked) {
            (Step::Mode, None) => "Next",
            _ => "Create",
        }
    }

    /// Esc. The stamp step goes back to the mode step, and keeps the typed stamp.
    /// Returns false when the popup closes.
    pub fn on_close(&mut self) -> bool {
        if self.step != Step::Stamp {
            return false;
        }
        self.step = Step::Mode;
        self.stamp_missing = false;
        true
    }

    pub fn on_action(&mut self, action: Action) -> Option<Effect> {
        match (self.step, action) {
            (
                Step::Mode,
                Action::Select(Select::Down | Select::Right | Select::Next)
                | Action::Edit(Edit::Type('j')),
            ) => self.mode = stepped(&self.mode, 1),
            (
                Step::Mode,
                Action::Select(Select::Up | Select::Left | Select::Prev)
                | Action::Edit(Edit::Type('k')),
            ) => self.mode = stepped(&self.mode, MODES.len() - 1),
            (Step::Mode, Action::Submit) => match &self.locked {
                Some(stamp) => return Some(self.effect(stamp.clone())),
                None => self.step = Step::Stamp,
            },
            (Step::Stamp, Action::Edit(edit)) => self.stamp.process(edit),
            (Step::Stamp, Action::Submit) => {
                let stamp = self.stamp.text.trim();
                if stamp.is_empty() {
                    self.stamp_missing = true;
                    return None;
                }
                return Some(self.effect(stamp.to_string()));
            }
            _ => {}
        }
        None
    }

    fn effect(&self, stamp: String) -> Effect {
        Effect::CreateBranch {
            mode: self.mode.clone(),
            stamp,
        }
    }

    pub fn render(&self, frame: &mut Frame) {
        let frame_area = frame.area();
        let width = frame_area.width.min(WIDTH);
        let inner_width = width.saturating_sub(4).max(1);

        let (top, field, bottom) = match self.step {
            Step::Mode => (self.mode_lines(inner_width), None, Vec::new()),
            Step::Stamp => {
                let (top, bottom) = self.stamp_lines(inner_width);
                let field = TextField::new("Stamp: ", &self.stamp.text, inner_width);
                (top, Some(field), bottom)
            }
        };
        let field_rows = field.as_ref().map_or(0, |field| field.rows);
        let rows = top.len() as u16 + field_rows + bottom.len() as u16;

        let height = frame_area.height.min(rows + 2);
        let area = Rect {
            x: frame_area.x + (frame_area.width - width) / 2,
            y: frame_area.y + (frame_area.height - height) / 2,
            width,
            height,
        };

        let mut title = vec![" Create Branch ".fg(INTERACTIVE).bold()];
        if self.locked.is_none() {
            let step = match self.step {
                Step::Mode => "1/2 ",
                Step::Stamp => "2/2 ",
            };
            title.push(step.dark_gray());
        }
        let block = Block::new()
            .title(Line::from(title))
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .border_style(Style::default().fg(INTERACTIVE));
        let inner = block.inner(area).inner(Margin::new(1, 0));
        frame.render_widget(Clear, area);
        frame.render_widget(block, area);

        let [top_area, field_area, bottom_area] = Layout::vertical([
            Constraint::Length(top.len() as u16),
            Constraint::Length(field_rows),
            Constraint::Min(0),
        ])
        .areas(inner);
        draw_lines(frame, top_area, top);
        if let Some(field) = field {
            field.render(frame, field_area);
        }
        draw_lines(frame, bottom_area, bottom);
    }

    fn mode_lines(&self, width: u16) -> Vec<Line<'static>> {
        let width = width as usize;
        let mut lines = wrap("Pick the game mode of the new branch.".gray(), width);
        for mode in &MODES {
            let selected = same(mode, &self.mode);
            lines.push(Line::default());
            lines.push(match selected {
                true => Line::from(vec!["\u{25b8} ".fg(INTERACTIVE), mode_label(mode)]),
                false => Line::from(vec!["  ".into(), mode_name(mode).gray()]),
            });
            let style = match selected {
                true => Style::new().white(),
                false => Style::new().dark_gray(),
            };
            let description = Span::styled(mode_description(mode), style);
            let wrapped = wrap(description, width.saturating_sub(INDENT.len()).max(1));
            lines.extend(wrapped.into_iter().map(|mut line| {
                line.spans.insert(0, INDENT.into());
                line
            }));
        }
        if let Some(stamp) = &self.locked {
            lines.push(Line::default());
            lines.extend(wrap(
                Line::from(vec!["Stamp: ".gray(), stamp.clone().magenta()]),
                width,
            ));
            lines.extend(wrap(
                "This checkpoint is locked already. The branch keeps its stamp."
                    .dark_gray()
                    .italic(),
                width,
            ));
        }
        lines
    }

    /// The lines above and below the stamp field.
    fn stamp_lines(&self, width: u16) -> (Vec<Line<'static>>, Vec<Line<'static>>) {
        let width = width as usize;
        let mut top = vec![Line::from(vec!["Mode: ".gray(), mode_label(&self.mode)])];
        top.push(Line::default());
        top.extend(wrap(
            "Give the current checkpoint a stamp so you can remember what happened in it.".gray(),
            width,
        ));
        top.push(Line::default());

        let note = if self.stamp_missing && self.stamp.text.trim().is_empty() {
            "Write a stamp first.".red().italic()
        } else {
            "A new checkpoint will be created with an empty chat history."
                .dark_gray()
                .italic()
        };
        let mut bottom = vec![Line::default()];
        bottom.extend(wrap(note, width));
        (top, bottom)
    }
}

fn wrap<'a>(text: impl Into<Text<'a>>, width: usize) -> Vec<Line<'static>> {
    wrap_and_tint(text.into(), width, Style::new())
}

/// The mode `by` places after `mode` in [`MODES`], wrapping around.
fn stepped(mode: &GameMode, by: usize) -> GameMode {
    let index = MODES.iter().position(|m| same(m, mode)).unwrap_or(0);
    MODES[(index + by) % MODES.len()].clone()
}

fn same(a: &GameMode, b: &GameMode) -> bool {
    std::mem::discriminant(a) == std::mem::discriminant(b)
}

fn mode_name(mode: &GameMode) -> &'static str {
    match mode {
        GameMode::Edit => " Edit ",
        GameMode::Play => " Play ",
        GameMode::Debug => " Debug ",
    }
}

fn mode_label(mode: &GameMode) -> Span<'static> {
    let style = match mode {
        GameMode::Edit => Style::new().cyan(),
        GameMode::Play => Style::new().green(),
        GameMode::Debug => Style::new().red(),
    };
    Span::styled(mode_name(mode), style.bold().reversed())
}

fn mode_description(mode: &GameMode) -> &'static str {
    match mode {
        GameMode::Edit => {
            "Build the world with the Lore Master. It plans the campaign with you, \
             and its workers forge, link and record the lore."
        }
        GameMode::Play => {
            "Play the campaign. The Action Master helps you pick an action each turn. \
             Play mode is a stub: its game systems are not built yet."
        }
        GameMode::Debug => {
            "Call the Dungeon Doctor. It examines the record of this checkpoint, \
             finds out what went wrong, and heals the campaign. Then it hands you back."
        }
    }
}

/// One labeled text input, wrapped to the popup width.
struct TextField<'a> {
    label: &'static str,
    text: &'a str,
    width: u16,
    rows: u16,
}

impl<'a> TextField<'a> {
    fn new(label: &'static str, text: &'a str, width: u16) -> Self {
        let typed = (label.len() + text.chars().count()) as u16;
        Self {
            label,
            text,
            width,
            rows: typed / width + 1,
        }
    }

    fn render(&self, frame: &mut Frame, area: Rect) {
        let line = Line::from(vec![
            Span::styled(self.label, Style::new().yellow().bold()),
            Span::raw(self.text),
        ]);
        frame.render_widget(Paragraph::new(line).wrap(Wrap { trim: false }), area);
        let typed = (self.label.len() + self.text.chars().count()) as u16;
        frame.set_cursor_position(Position {
            x: area.x + typed % self.width,
            y: area.y + typed / self.width,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn type_text(popup: &mut CreateBranch, text: &str) {
        for ch in text.chars() {
            popup.on_action(Action::Edit(Edit::Type(ch)));
        }
    }

    fn created(effect: Option<Effect>) -> Option<(GameMode, String)> {
        match effect {
            Some(Effect::CreateBranch { mode, stamp }) => Some((mode, stamp)),
            _ => None,
        }
    }

    #[test]
    fn the_mode_step_picks_the_mode_then_the_stamp_step_creates() {
        let mut popup = CreateBranch::new(GameMode::Edit, None);
        type_text(&mut popup, "x");
        popup.on_action(Action::Select(Select::Down));
        assert!(popup.on_action(Action::Submit).is_none());
        assert!(popup.is_stamp_step());

        type_text(&mut popup, "At the gate");
        let (mode, stamp) = created(popup.on_action(Action::Submit)).unwrap();
        assert!(matches!(mode, GameMode::Play));
        assert_eq!(stamp, "At the gate", "keys on the mode step type nothing");
    }

    #[test]
    fn the_mode_step_cycles_through_all_modes() {
        let mut popup = CreateBranch::new(GameMode::Edit, Some("Fork"));
        popup.on_action(Action::Select(Select::Up));
        assert!(matches!(popup.mode, GameMode::Debug));
        popup.on_action(Action::Edit(Edit::Type('j')));
        assert!(matches!(popup.mode, GameMode::Edit));
        popup.on_action(Action::Select(Select::Down));
        popup.on_action(Action::Select(Select::Down));
        let (mode, _) = created(popup.on_action(Action::Submit)).unwrap();
        assert!(matches!(mode, GameMode::Debug));
    }

    #[test]
    fn the_stamp_step_needs_a_stamp() {
        let mut popup = CreateBranch::new(GameMode::Edit, None);
        popup.on_action(Action::Submit);
        type_text(&mut popup, "   ");
        assert!(popup.on_action(Action::Submit).is_none());
        assert!(popup.stamp_missing);
    }

    #[test]
    fn esc_on_the_stamp_step_goes_back_and_keeps_the_stamp() {
        let mut popup = CreateBranch::new(GameMode::Edit, None);
        popup.on_action(Action::Submit);
        type_text(&mut popup, "Done");
        assert!(popup.on_close());
        assert!(!popup.is_stamp_step());
        assert!(!popup.on_close(), "Esc on the mode step closes the popup");

        popup.on_action(Action::Submit);
        let (_, stamp) = created(popup.on_action(Action::Submit)).unwrap();
        assert_eq!(stamp, "Done");
    }

    #[test]
    fn a_locked_checkpoint_creates_from_the_mode_step() {
        let mut popup = CreateBranch::new(GameMode::Play, Some("Fork"));
        assert_eq!(popup.enter_hint(), "Create");
        let (mode, stamp) = created(popup.on_action(Action::Submit)).unwrap();
        assert!(matches!(mode, GameMode::Play));
        assert_eq!(stamp, "Fork");
    }
}
