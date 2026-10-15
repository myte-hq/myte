use myte_core::icons;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Stylize;
use ratatui::text::{Line, Span, ToSpan};
use ratatui::widgets::Widget;

use myte_dm::session::Awaiting;

use crate::pane::Pane;
use crate::pane::status::{JUMP_ACTION, JUMP_KEY};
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
        let status = state.pane.status(&state.data.session);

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
                    Popup::Search(..) => {
                        left.push(Span::from(MID_DOT));
                        left.extend(left_keybind("Ctrl+N/P", "Select"));
                        left.push(Span::from(MID_DOT));
                        left.extend(left_keybind("Enter", "Inspect"));
                    }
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
                            left.extend(left_keybind("Ctrl+N/P", "Select"));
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
                        Pane::Inspect(..) => {
                            left.extend(left_keybind("Esc", "Hub"));
                            left.push(Span::from(MID_DOT));
                            left.extend(left_keybind(UP_DOWN, "Scroll"));
                        }
                        Pane::Timeline(..) => {
                            left.extend(left_keybind("Esc", "Hub"));
                            left.push(Span::from(MID_DOT));
                            left.extend(left_keybind(LEFT_RIGHT, "Select agent"));
                            left.push(Span::from(MID_DOT));
                            left.extend(left_keybind("Tab", "Agent chat"));
                            left.push(Span::from(MID_DOT));
                            left.extend(left_keybind("Enter", "Main chat"));
                        }
                        Pane::Chat(..) => {
                            left.extend(left_keybind("Esc", "Hub"));
                            left.push(Span::from(MID_DOT));
                            left.extend(left_keybind("Tab", "Timeline"));
                            if status.is_current() && !state.data.streaming.is_streaming() {
                                for (key, action) in chat_keybinds(state) {
                                    left.push(Span::from(MID_DOT));
                                    left.extend(left_keybind(key, action));
                                }
                            }
                        }
                        Pane::Worker(..) => {
                            left.extend(left_keybind("Esc", "Hub"));
                            left.push(Span::from(MID_DOT));
                            left.extend(left_keybind("Tab", "Timeline"));
                        }
                    }
                    if status.has_jump() {
                        left.push(Span::from(MID_DOT));
                        left.extend(left_keybind(JUMP_KEY, JUMP_ACTION));
                    }
                }
            }
        }

        fn right_keybind(key: &'static str, icon: &'static str) -> Vec<Span<'static>> {
            vec![
                key.gray(),
                ":".gray(),
                format!("{icon} ").gray().bold(),
                " ".to_span(),
            ]
        }

        let mut right = Vec::new();
        right.push("Ctrl+ ".gray());
        if matches!(state.pane.shown(), Pane::SessionHub | Pane::Inspect(..)) {
            right.extend(right_keybind("F", icons::search()));
        }
        if matches!(state.pane.shown(), Pane::Chat(..) | Pane::Worker(..)) {
            right.extend(right_keybind("F", icons::find()));
            if state.data.show_tool_calls {
                right.extend(right_keybind("E", icons::hide_tool_calls()));
            } else {
                right.extend(right_keybind("E", icons::show_tool_calls()));
            }

            if state.data.show_reasoning {
                right.extend(right_keybind("R", icons::hide_reasoning()));
            } else {
                right.extend(right_keybind("R", icons::show_reasoning()));
            }
        }

        let undoable =
            state.pane.allows_undo(&state.data.session) && !state.data.session.active_locked();
        let active = state.data.session.active_checkpoint().1;
        if undoable && !active.nodes().is_empty() {
            right.extend(right_keybind("Z", icons::undo()));
        }

        if undoable && !active.undone().is_empty() {
            right.extend(right_keybind("Y", icons::redo()));
        }

        if !state.data.session.is_empty() && state.popup.is_none() {
            right.extend(right_keybind("S", icons::save()));
        }

        if state.data.streaming.is_streaming() {
            if state.data.streaming.interrupt.is_some() {
                right.extend(right_keybind("I", icons::paused()));
            }
            right.extend(right_keybind("C", icons::stopped()));
        }

        right.extend(right_keybind("O", icons::config()));
        right.extend(right_keybind("L", icons::console()));
        right.extend(right_keybind("H", icons::help()));
        right.extend(right_keybind("Q", icons::quit()));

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
        Awaiting::Message | Awaiting::FollowUp if typed => vec![("Enter", "Send message")],
        Awaiting::Message | Awaiting::FollowUp => Vec::new(),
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
        Awaiting::Kickoff {
            allow_custom_message: true,
            ..
        } if typed => vec![("Enter", "Send message")],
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
