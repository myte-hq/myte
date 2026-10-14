use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Stylize;
use ratatui::text::{Line, Span, ToSpan};
use ratatui::widgets::Widget;

use myte_dm::session::Awaiting;

use crate::pane::Pane;
use crate::state::{AppState, Popup};
use crate::ui::{ARROWS, LEFT_RIGHT, MID_DOT, UP_DOWN};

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
                    Popup::NewCheckpoint(popup) => {
                        if popup.switches_fields() {
                            left.push(Span::from(MID_DOT));
                            left.extend(left_keybind(UP_DOWN, "Field"));
                        }
                        left.push(Span::from(MID_DOT));
                        left.extend(left_keybind(LEFT_RIGHT, "Mode"));
                        left.push(Span::from(MID_DOT));
                        left.extend(left_keybind("Enter", "Create"));
                    }
                    Popup::Help(..) => {}
                    Popup::Config(config) if config.picker_open() => {
                        left.push(Span::from(MID_DOT));
                        left.extend(left_keybind(UP_DOWN, "Move"));
                        left.push(Span::from(MID_DOT));
                        left.extend(left_keybind("Enter", "Use model"));
                    }
                    Popup::Config(config) => {
                        if let Some(copy) = config.sign_in_copy() {
                            left.push(Span::from(MID_DOT));
                            left.extend(left_keybind("Alt+Y", copy));
                        }
                        left.push(Span::from(MID_DOT));
                        left.extend(left_keybind(UP_DOWN, "Field"));
                        left.push(Span::from(MID_DOT));
                        left.extend(left_keybind(LEFT_RIGHT, "Provider"));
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
                } else if state.pane.find_open() {
                    left.extend(left_keybind("Esc", "Close search"));
                    left.push(Span::from(MID_DOT));
                    left.extend(left_keybind("Enter/Ctrl+N", "Next"));
                    left.push(Span::from(MID_DOT));
                    left.extend(left_keybind("Ctrl+P", "Previous"));
                } else {
                    match state.pane.shown() {
                        Pane::SessionSelect => {
                            left.extend(left_keybind("Esc", "Exit app"));
                            left.push(Span::from(MID_DOT));
                            if state.pane.picker_input().trim().is_empty() {
                                left.extend(left_keybind("Enter", "Continue session"));
                            } else {
                                left.extend(left_keybind("Enter", "Open or create"));
                                left.push(Span::from(MID_DOT));
                                left.extend(left_keybind("Ctrl+Enter", "Create new"));
                            }
                        }
                        Pane::SessionHub => {
                            left.extend(left_keybind("Esc", "Sessions"));
                            left.push(Span::from(MID_DOT));
                            left.extend(left_keybind(ARROWS, "Select checkpoint"));
                        }
                        Pane::Campaign => {}
                        Pane::Timeline => {
                            left.extend(left_keybind("Esc", "Hub"));
                            left.push(Span::from(MID_DOT));
                            left.extend(left_keybind(LEFT_RIGHT, "Select agent"));
                            left.push(Span::from(MID_DOT));
                            left.extend(left_keybind("Enter", "Open chat"));
                        }
                        Pane::Chat => {
                            left.extend(left_keybind("Esc", "Hub"));
                            if !state.data.streaming.is_streaming() {
                                for (key, action) in chat_keybinds(state) {
                                    left.push(Span::from(MID_DOT));
                                    left.extend(left_keybind(key, action));
                                }
                            }
                        }
                        Pane::Worker(_worker_id) => {
                            left.extend(left_keybind("Esc", "Hub"));
                        }
                    }
                }
            }
        }

        fn right_keybind(key: &'static str, action: &'static str) -> Vec<Span<'static>> {
            vec![key.gray(), ":".gray(), action.gray().bold(), " ".to_span()]
        }

        let mut right = Vec::new();
        right.push("Ctrl+ ".gray());
        if matches!(state.pane.shown(), Pane::Chat | Pane::Worker(..)) {
            right.extend(right_keybind("F", "🔎 "));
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

        let locked = state.data.session.active_locked();
        if !locked && !state.data.session.active_checkpoint().1.nodes().is_empty() {
            right.extend(right_keybind("Z", "↩️ "));
        }

        if !locked && !state.data.session.active_checkpoint().1.undone().is_empty() {
            right.extend(right_keybind("Y", "↪️ "));
        }

        if !state.data.session.is_empty() && state.popup.is_none() {
            right.extend(right_keybind("S", "💾 "));
        }

        if state.data.streaming.is_streaming() {
            if state.data.streaming.interrupt.is_some() {
                right.extend(right_keybind("I", "⏸️ "));
            }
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

/// Chat keys for the current `Awaiting`, when no round is in flight.
fn chat_keybinds(state: &AppState) -> Vec<(&'static str, &'static str)> {
    if state.data.session.active_locked() {
        return Vec::new();
    }
    let typed = !state.pane.chat_input().trim().is_empty();
    let awaiting = state.data.session.awaiting();
    match awaiting {
        Awaiting::Message | Awaiting::FollowUp => vec![("Enter", "Send message")],
        Awaiting::Choice {
            allow_text_input: true,
            ..
        } if typed => vec![("Enter", "Send message")],
        Awaiting::Choice { .. } => {
            let mut keys = vec![(UP_DOWN, "Move")];
            keys.extend(
                state
                    .pane
                    .choice_enter(awaiting)
                    .map(|action| ("Enter", action)),
            );
            keys
        }
        Awaiting::Commit { .. } if typed => vec![("Enter", "Discuss")],
        Awaiting::Commit { .. } => vec![("Enter", "Confirm")],
        Awaiting::Kickoff { .. } => vec![("Enter", "Start round")],
        Awaiting::Recover { auto: false, .. } => {
            vec![("Enter", "Retry"), ("Ctrl+Z", "Undo")]
        }
        Awaiting::Recover { .. } => vec![("Enter", "Retry")],
        Awaiting::Nothing => Vec::new(),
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
