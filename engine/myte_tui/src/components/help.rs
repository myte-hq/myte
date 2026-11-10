use std::borrow::Cow;

use ratatui::Frame;
use ratatui::layout::{Margin, Rect};
use ratatui::style::{Style, Stylize};
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{Block, BorderType, Borders, Clear, Paragraph};

use crate::action::{Action, Edit};
use crate::state::{Effect, ScrollState};
use crate::ui::wrap::wrap_and_tint;
use crate::ui::{ARROWS, DOWN, INTERACTIVE, LEFT_RIGHT, UP, UP_DOWN};

pub struct Help {
    scroll: ScrollState,
    /// The first row of each section after the table of contents, from the last render.
    sections: Vec<usize>,
}

impl Default for Help {
    fn default() -> Self {
        Self {
            scroll: ScrollState::pager(),
            sections: Vec::new(),
        }
    }
}

impl Help {
    pub fn on_action(&mut self, action: Action) -> Option<Effect> {
        match action {
            Action::Submit => return Some(Effect::ClosePopup),
            Action::Edit(Edit::Type(digit)) if digit.is_ascii_digit() => {
                let section = digit.to_digit(10).and_then(|n| n.checked_sub(1));
                if let Some(&row) = section.and_then(|i| self.sections.get(i as usize)) {
                    self.scroll.to(row);
                }
                return None;
            }
            _ => {}
        }
        if let Some(scroll) = action.pager_scroll() {
            self.scroll.process(scroll);
        }
        None
    }

    pub fn render(&mut self, frame: &mut Frame) {
        let frame_area = frame.area();
        let width = frame_area.width.min(80);

        fn keybind(key: impl Into<Cow<'static, str>>, action: &'static str) -> Vec<Span<'static>> {
            vec![Span::raw(key).green(), ": ".gray(), action.bold()]
        }

        let toc = vec![
            Line::from("Table of contents".bold()),
            Line::from("1. Key bindings".magenta()),
            Line::from("2. How to Play".magenta()),
            Line::from(""),
            Line::from("Use the number keys to jump between chapters.").gray(),
            Line::from(""),
        ];
        let sections: Vec<Vec<Line>> = vec![
            vec![
                Line::from("1. Key bindings".magenta().bold()),
                Line::from("In this help".gray().italic()),
                Line::from(keybind(UP_DOWN, "Scroll up/down like the mouse wheel")),
                Line::from(keybind("K / J", "Scroll one line up/down")),
                Line::from(keybind("Ctrl + P / N", "Scroll half a page up/down")),
                Line::from(keybind("1 / 2", "Go to a section")),
                Line::from(keybind("Enter", "Close the help")),
                Line::from(""),
                Line::from("General interaction".gray().italic()),
                Line::from(keybind(
                    "Esc",
                    "Close popup, console or search, else go to the parent pane",
                )),
                Line::from(keybind("Esc (in the Hub)", "Open the menu")),
                Line::from(keybind(ARROWS, "Select up/down/left/right")),
                Line::from(keybind("Ctrl + N / P", "Select next/previous")),
                Line::from(keybind("Enter / Ctrl + Space", "Submit")),
                Line::from(keybind("Mouse wheel", "Scroll")),
                Line::from(""),
                Line::from("When a scrolling pane is focused".gray().italic()),
                Line::from(keybind("Ctrl + T / B", "Scroll to top/bottom")),
                Line::from(keybind("Page Up / Page Down", "Scroll a full page up/down")),
                Line::from(keybind("Ctrl + U / D", "Scroll half a page up/down")),
                Line::from(keybind("Ctrl + K / J", "Scroll one line up/down")),
                Line::from(""),
                Line::from("When no text input is focused".gray().italic()),
                Line::from(keybind("K / J", "Scroll one line up/down")),
                Line::from("With nothing to select, also:".gray()),
                Line::from(keybind(UP_DOWN, "Scroll up/down like the mouse wheel")),
                Line::from(keybind("Ctrl + P / N", "Scroll half a page up/down")),
                Line::from(""),
                Line::from("When text input is focused".gray().italic()),
                Line::from(keybind("Backspace", "Erase symbol")),
                Line::from(keybind("Shift/Alt + Enter", "Insert a newline")),
                Line::from(keybind("Ctrl + W", "Erase word")),
                Line::from(keybind("Ctrl + X", "Clear text")),
                Line::from(keybind("Alt + Y", "Copy text")),
                Line::from("In the chat input, also:".gray()),
                Line::from(keybind(LEFT_RIGHT, "Move the cursor")),
                Line::from(keybind(format!("Ctrl + {LEFT_RIGHT}"), "Move the cursor one word")),
                Line::from(keybind("Home / End", "Move the cursor to the line start/end")),
                Line::from(""),
                Line::from("Always available".gray().italic()),
                Line::from(keybind("Ctrl + Q", "Save and exit app")),
                Line::from(keybind("Ctrl + C", "Interrupt round, keep its work")),
                Line::from(keybind("Ctrl + Z", "Undo last node, cancel round")),
                Line::from(keybind("Ctrl + Y", "Redo undone node")),
                Line::from(keybind("Ctrl + O", "Open or create a session")),
                Line::from(keybind("Ctrl + S", "Save the session to a session file")),
                Line::from(keybind("Ctrl + I", "Import a campaign file, undo reverts it")),
                Line::from(keybind("Ctrl + E", "Export the viewed campaign to a file")),
                Line::from(keybind("Ctrl + V", "Open/close provider settings")),
                Line::from(keybind("Ctrl + L", "Open/close console")),
                Line::from(keybind("Ctrl + H", "Open/close help")),
                Line::from(keybind(
                    format!("Alt + {LEFT_RIGHT}"),
                    "Go back/forward in the pane history",
                )),
                Line::from(keybind("Ctrl + G", "Go to the view of the active checkpoint")),
                Line::from(keybind("Ctrl + A", "Show the agents of the viewed checkpoint")),
                Line::from(keybind("F12", "Call the Dungeon Doctor on the viewed checkpoint")),
                Line::from(""),
                Line::from("In the menu".gray().italic()),
                Line::from(keybind(format!("{UP_DOWN} / K / J"), "Move up/down")),
                Line::from(keybind("Enter / Space", "Use the selected entry")),
                Line::from(keybind("1 - 9", "Use the entry with that number")),
                Line::from(keybind("Esc", "Close the menu")),
                Line::from(
                    "  Esc in an entry goes back to the menu. Ctrl + O, S, I, E or V open their entry alone."
                        .gray(),
                ),
                Line::from(""),
                Line::from("In Open and Save".gray().italic()),
                Line::from(keybind("Type", "Filter the sessions, or name a new one")),
                Line::from(keybind("Ctrl + N / P", "Select the next/previous session")),
                Line::from(keybind("Enter (Open)", "Open the session, or create it")),
                Line::from(keybind("Enter (Save)", "Save to the session, overwrite it")),
                Line::from(keybind("Esc", "Go back to the menu")),
                Line::from(""),
                Line::from("In the Hub".gray().italic()),
                Line::from(keybind(LEFT_RIGHT, "View the parent/first child")),
                Line::from(keybind("1 - 9", "View the child with that number")),
                Line::from(keybind(UP_DOWN, "Scroll the campaign")),
                Line::from(keybind("Enter", "Open the chat of this checkpoint")),
                Line::from(keybind("Tab", "Show the timeline of this checkpoint")),
                Line::from(keybind("a", "Show the agents of this checkpoint")),
                Line::from(keybind("c", "Create a branch of this checkpoint")),
                Line::from(keybind("t", "Table: mark party members as players or companions")),
                Line::from(keybind("Del", "Delete this checkpoint, when it has no branches")),
                Line::from(keybind("Ctrl + F", "Search the lore of this checkpoint")),
                Line::from(""),
                Line::from("In the agents".gray().italic()),
                Line::from(keybind(UP_DOWN, "Select an agent, the master is last")),
                Line::from(keybind("Page Up / Page Down", "Scroll its chat")),
                Line::from(keybind("Enter", "Open the chat of the selected agent")),
                Line::from(keybind("Tab", "Open the chat of the selected agent")),
                Line::from(""),
                Line::from("When searching the lore".gray().italic()),
                Line::from(keybind("Type", "Filter by name, text or metadata")),
                Line::from(keybind("Ctrl + N / P", "Select the next/previous entry")),
                Line::from(keybind("Enter", "Inspect the selected or first entry")),
                Line::from(keybind("Esc / Ctrl + F", "Close the search")),
                Line::from(""),
                Line::from("When inspecting a lore entry".gray().italic()),
                Line::from(keybind(UP_DOWN, "Scroll up/down like the mouse wheel")),
                Line::from(keybind("Ctrl + F", "Search the lore again")),
                Line::from(keybind("Alt + Left", "Go back to the entry before")),
                Line::from(""),
                Line::from("In the chat".gray().italic()),
                Line::from(keybind("Enter", "Send, confirm, start or retry the round")),
                Line::from(keybind(
                    "Tab",
                    "Show the timeline, on the column of this agent",
                )),
                Line::from(keybind(UP_DOWN, "Move in the choice list")),
                Line::from(keybind("Enter (on choice)", "Choose/clear the choice")),
                Line::from(keybind("Enter (on submit)", "Send the chosen choices")),
                Line::from(keybind(
                    "Space (empty input)",
                    "Same as Enter in a choice list",
                )),
                Line::from(keybind("Ctrl + R", "Chat detail: slim, tools, full")),
                Line::from(keybind(
                    "Ctrl + F",
                    "Search the transcript and the agent context",
                )),
                Line::from(""),
                Line::from("When searching a chat".gray().italic()),
                Line::from(keybind(
                    format!("Enter / {DOWN} / Ctrl + N"),
                    "Go to the next match",
                )),
                Line::from(keybind(
                    format!("{UP} / Ctrl + P"),
                    "Go to the previous match",
                )),
                Line::from(keybind("Esc / Ctrl + F", "Close the search")),
                Line::from(""),
                Line::from("In the timeline".gray().italic()),
                Line::from(keybind(LEFT_RIGHT, "Select an agent column")),
                Line::from(keybind("Enter", "Open the chat of the selected agent")),
                Line::from(keybind("Tab", "Show the agents, on the same agent")),
                Line::from(
                    "  After 1 s with no key, the view follows new events. A key returns it."
                        .gray(),
                ),
                Line::from(""),
                Line::from("In Create Branch".gray().italic()),
                Line::from(keybind(UP_DOWN, "Pick the game mode: edit or play")),
                Line::from(keybind("Enter", "Go to the stamp, or create the branch")),
                Line::from(keybind("Esc (on the stamp)", "Go back to the game mode")),
                Line::from(""),
                Line::from("In the provider settings".gray().italic()),
                Line::from(keybind(UP_DOWN, "Move between fields")),
                Line::from(keybind(LEFT_RIGHT, "Change the provider")),
                Line::from(keybind(
                    "Enter",
                    "Sign in/out, open the model list, or apply",
                )),
                Line::from(keybind("Ctrl + Enter", "Apply the settings")),
                Line::from(keybind(
                    "Alt + Y",
                    "Copy the field, device code or sign-in URL",
                )),
                Line::from(keybind("Esc", "Close the model list or cancel the sign-in")),
                Line::from(keybind("Type (model list)", "Filter the models")),
                Line::from(keybind("Enter (model list)", "Use the selected model")),
                Line::from(""),
            ],
            std::iter::once(Line::from("2. How to play".magenta().bold()))
                .chain(include_str!("help/how_to_play.md").lines().map(Line::from))
                .collect(),
        ];

        let text_width = width.saturating_sub(4); // 2 border cols + 2 margin cols
        let wrap = |lines: Vec<Line<'static>>| {
            wrap_and_tint(Text::from(lines), text_width.into(), Style::default())
        };
        let mut help_lines = wrap(toc);
        self.sections = sections
            .into_iter()
            .map(|section| {
                let row = help_lines.len();
                help_lines.extend(wrap(section));
                row
            })
            .collect();
        let total_height = help_lines.len();

        let viewport_height = frame_area
            .height
            .saturating_sub(2)
            .min(u16::try_from(total_height).unwrap_or(u16::MAX));
        self.scroll.readjust(viewport_height, total_height);

        let area = Rect {
            x: frame_area.x + (frame_area.width - width) / 2,
            y: frame_area.y + frame_area.height.saturating_sub(viewport_height + 2) / 2,
            width,
            height: viewport_height + 2, // text rows plus borders
        };

        let block = Block::new()
            .title("Myte TUI Help".fg(INTERACTIVE).bold())
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .border_style(Style::default().fg(INTERACTIVE));
        let inner = block.inner(area);

        frame.render_widget(Clear, area);
        frame.render_widget(block, area);
        frame.render_widget(
            Paragraph::new(Text::from(help_lines)).scroll(self.scroll.paragraph_scroll()),
            inner.inner(Margin::new(1, 0)),
        );
    }
}
