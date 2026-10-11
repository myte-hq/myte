use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Stylize;
use ratatui::text::{Line, Span, ToSpan};
use ratatui::widgets::Widget;

use crate::pane::Pane;
use crate::state::{AppState, Popup};
use crate::ui::MID_DOT;

pub struct HintLine<'a> {
    left: Line<'a>,
    right: Line<'a>,
}

impl<'a> HintLine<'a> {
    pub fn new(state: &'a AppState) -> Self {
        fn left_keybind(key: &'static str, action: &'static str) -> Vec<Span<'static>> {
            vec![key.green(), ": ".gray(), action.bold()]
        }

        let mut left = Vec::new();

        match &state.popup {
            Some(popup) => {
                let esc = match popup {
                    Popup::Config(config) if config.picker_open() => "Close list",
                    Popup::Config(config) if config.browser_sign_in_open() => "Cancel sign-in",
                    _ => "Close popup",
                };
                left.extend(left_keybind("Esc", esc));
                match popup {
                    Popup::SaveAs(..) => {
                        left.push(Span::from(MID_DOT));
                        left.extend(left_keybind("Enter", "Confirm"));
                    }
                    Popup::Help(..) => {}
                    Popup::Config(config) if config.picker_open() => {
                        left.push(Span::from(MID_DOT));
                        left.extend(left_keybind("↑/↓", "Move"));
                        left.push(Span::from(MID_DOT));
                        left.extend(left_keybind("Enter", "Use model"));
                    }
                    Popup::Config(..) => {
                        left.push(Span::from(MID_DOT));
                        left.extend(left_keybind("↑/↓", "Field"));
                        left.push(Span::from(MID_DOT));
                        left.extend(left_keybind("←/→", "Provider"));
                        left.push(Span::from(MID_DOT));
                        left.extend(left_keybind("Enter", "Select"));
                        left.push(Span::from(MID_DOT));
                        left.extend(left_keybind("Ctrl+Enter", "Apply"));
                    }
                }
            }
            None => {
                if state.data.show_console {
                    left.extend(left_keybind("Esc", "Close console"));
                } else {
                    match state.pane.shown() {
                        Pane::SessionSelect => {
                            left.extend(left_keybind("Esc", "Exit app"));
                            left.push(Span::from(MID_DOT));
                            left.extend(left_keybind("Enter", "Confirm"));
                        }
                        Pane::SessionHub => {
                            left.extend(left_keybind("Esc", "Session Select"));
                            left.push(Span::from(MID_DOT));
                            left.extend(left_keybind("Enter", "Chat"));
                        }
                        Pane::Campaign => {}
                        Pane::Timeline => {}
                        Pane::Chat => {
                            left.extend(left_keybind("Esc", "Session Hub"));
                            if !state.data.streaming.is_streaming() {
                                left.push(Span::from(MID_DOT));
                                left.extend(left_keybind("Enter", "Send message"));
                            }
                        }
                        Pane::Worker(_worker_id) => {}
                    }
                }
            }
        }

        fn right_keybind(key: &'static str, action: &'static str) -> Vec<Span<'static>> {
            vec![key.gray(), ":".gray(), action.gray().bold(), " ".to_span()]
        }

        let mut right = Vec::new();
        right.push("Ctrl+ ".gray());
        if matches!(state.pane.shown(), Pane::Chat) {
            if state.data.show_tool_calls {
                right.extend(right_keybind("E", "📕 "));
            } else {
                right.extend(right_keybind("E", "📗 "));
            }

            if state.data.show_reasoning {
                right.extend(right_keybind("R", "🗨️ "));
            } else {
                right.extend(right_keybind("R", "💭 "));
            }
        }

        if !state.data.session.active_checkpoint().1.nodes.is_empty() {
            right.extend(right_keybind("Z", "↩️ "));
        }

        if !state.data.session.active_checkpoint().1.redo.is_empty() {
            right.extend(right_keybind("Y", "↪️ "));
        }

        if !state.data.session.is_empty() && state.popup.is_none() {
            right.extend(right_keybind("S", "💾 "));
        }

        if state.data.streaming.is_streaming() {
            right.extend(right_keybind("C", "⏹️ "));
        }

        right.extend(right_keybind("O", "⚙️ "));
        right.extend(right_keybind("L", "🪧 "));
        right.extend(right_keybind("H", "❓ "));
        right.extend(right_keybind("Q", "❌"));

        Self {
            left: Line::from(left),
            right: Line::from(right),
        }
    }
}

impl Widget for HintLine<'_> {
    fn render(self, area: Rect, buf: &mut Buffer)
    where
        Self: Sized,
    {
        let (left_w, right_w) = resolve_areas(
            area.width,
            self.left.width() as u16,
            self.right.width() as u16,
        );

        self.left.render(
            Rect {
                x: area.x,
                y: area.y,
                width: left_w,
                height: 1,
            },
            buf,
        );

        if right_w > 0 {
            self.right.render(
                Rect {
                    x: area.x + area.width - right_w,
                    y: area.y,
                    width: right_w,
                    height: 1,
                },
                buf,
            )
        }
    }
}

fn resolve_areas(status_w: u16, left_w: u16, right_w: u16) -> (u16, u16) {
    let Some(rest) = status_w.checked_sub(left_w + 1) else {
        return (status_w, 0);
    };
    (left_w, rest.min(right_w))
}
