use ratatui::Frame;
use ratatui::layout::{Margin, Rect};
use ratatui::style::{Color, Style, Stylize};
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{Block, BorderType, Borders, Clear, Paragraph};

use crate::action::Action;
use crate::state::{Effect, ScrollState};
use crate::ui::wrap::wrap_and_tint;

pub struct Help {
    scroll: ScrollState,
}

impl Default for Help {
    fn default() -> Self {
        Self {
            scroll: ScrollState::pager(),
        }
    }
}

impl Help {
    pub fn on_action(&mut self, action: Action) -> Option<Effect> {
        match action {
            Action::Submit => Some(Effect::ClosePopup),
            Action::Scroll(scroll) => {
                self.scroll.process(scroll);
                None
            }
            _ => None,
        }
    }

    pub fn render(&mut self, frame: &mut Frame) {
        let frame_area = frame.area();
        let width = frame_area.width.min(80);

        fn keybind(key: &'static str, action: &'static str) -> Vec<Span<'static>> {
            vec![key.green(), ": ".gray(), action.bold()]
        }

        let help: Vec<_> = vec![
            vec![Line::from("How to play".bold())],
            include_str!("help/how_to_play.md")
                .lines()
                .map(Line::from)
                .collect(),
            vec![
                Line::from("Key bindings".bold()),
                Line::from(""),
                Line::from("Always available".gray().italic()),
                Line::from(keybind("Ctrl + Q", "Exit app")),
                Line::from(keybind("Ctrl + C", "Cancel round, restore prompt")),
                Line::from(keybind("Ctrl + I", "Interrupt round, keep its work")),
                Line::from(keybind("Ctrl + Z", "Undo last node, cancel round")),
                Line::from(keybind("Ctrl + Y", "Redo undone node")),
                Line::from(keybind("Ctrl + S", "Save session as new name")),
                Line::from(keybind("Ctrl + L", "Show/hide console")),
                Line::from(keybind("Ctrl + H", "Show/hide help")),
                Line::from(keybind("Ctrl + O", "Show/hide provider settings")),
                Line::from(""),
                Line::from("General interaction".gray().italic()),
                Line::from(keybind("Esc", "Close focused component or exit app")),
                Line::from(keybind("Arrow Keys", "Select left/right/up/down")),
                Line::from(keybind("Enter", "Submit")),
                Line::from(keybind("Ctrl + Enter", "Submit (new)")),
                Line::from(""),
                Line::from("When viewing a chat".gray().italic()),
                Line::from(keybind("Ctrl + E", "Show/hide tool calls")),
                Line::from(keybind("Ctrl + R", "Show/hide reasoning")),
                Line::from(keybind(
                    "Ctrl + F",
                    "Search the transcript and the agent context",
                )),
                Line::from(""),
                Line::from("When searching a chat".gray().italic()),
                Line::from(keybind("Enter / Ctrl + N", "Go to the next match")),
                Line::from(keybind("Ctrl + P", "Go to the previous match")),
                Line::from(keybind("Tab", "Scroll the other view")),
                Line::from(keybind("Esc", "Close the search")),
                Line::from(""),
                Line::from("When text input is focused".gray().italic()),
                Line::from(keybind("Backspace", "Erase Symbol")),
                Line::from(keybind("Shift + Enter", "Insert a newline")),
                Line::from(keybind("Ctrl + W", "Erase Word")),
                Line::from(keybind("Ctrl + X", "Clear Text")),
                Line::from(keybind("Alt + Y", "Copy Text")),
                Line::from(""),
                Line::from("When a scrolling pane is focused".gray().italic()),
                Line::from(keybind("Ctrl + T / B", "Scroll to top/bottom")),
                Line::from(keybind("Page Up / Page Down", "Scroll a full page up/down")),
                Line::from(keybind("Ctrl + U / D", "Scroll half a page up/down")),
                Line::from(keybind("Ctrl + J / K", "Scroll one line up/down")),
            ],
        ]
        .into_iter()
        .flatten()
        .collect();

        let text_width = width.saturating_sub(4); // 2 border cols + 2 margin cols
        let help_lines = wrap_and_tint(Text::from(help), text_width.into(), Style::default());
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
            .title("Myte TUI Help".green().bold())
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .border_style(Style::default().fg(Color::Green));
        let inner = block.inner(area);

        frame.render_widget(Clear, area);
        frame.render_widget(block, area);
        frame.render_widget(
            Paragraph::new(Text::from(help_lines)).scroll(self.scroll.paragraph_scroll()),
            inner.inner(Margin::new(1, 0)),
        );
    }
}
