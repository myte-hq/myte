use std::collections::HashMap;

use myte_dm::session::Awaiting;
use myte_dm::tools::WorkerId;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style, Stylize};
use ratatui::text::Line;
use ratatui::widgets::{Block, BorderType, Borders};

use crate::action::Action;
use crate::components::chat::{MainChat, WorkerChat};
use crate::components::hub::Hub;
use crate::components::session_picker::SessionPicker;
use crate::components::timeline::Timeline;
use crate::state::{AppData, Effect};
use crate::ui::{INTERACTIVE, MID_DOT};

/// Pane identifier, used to select pane component + data source.
#[derive(Debug, Default, Clone, PartialEq, Eq, Hash)]
pub enum Pane {
    /// Session picker - replace loaded session or create new
    #[default]
    SessionSelect,
    /// Session hub view - shows session stats and lists checkpoints.
    SessionHub,
    /// Browse campaign state
    #[expect(dead_code, reason = "campaign pane WIP")]
    Campaign,
    /// Read-only table of the rounds of the active checkpoint: one row per event,
    /// one column per agent.
    Timeline,
    /// Master agent chat
    Chat,
    /// View full worker chat history
    Worker(WorkerId),
}

impl Pane {
    pub fn title(&self) -> &'static str {
        match self {
            Pane::SessionSelect => "Sessions",
            Pane::SessionHub => "Hub",
            Pane::Campaign => "Campaign",
            Pane::Timeline => "Timeline",
            Pane::Chat => "Chat",
            Pane::Worker(..) => "Worker Output",
        }
    }

    pub fn breadcrumbs(&self) -> &'static [&'static str] {
        match self {
            Pane::SessionSelect => &[],
            Pane::SessionHub => &["Session"],
            Pane::Chat | Pane::Campaign | Pane::Timeline | Pane::Worker(..) => &["Session", "Hub"],
        }
    }

    pub fn zoom_out(&self) -> Option<Pane> {
        match self {
            Pane::SessionSelect => None,
            Pane::SessionHub => Some(Pane::SessionSelect),
            Pane::Campaign | Pane::Chat | Pane::Timeline | Pane::Worker(..) => {
                Some(Pane::SessionHub)
            }
        }
    }
}

/// Tracks the currently shown pane and holds the internal component state of all panes.
#[derive(Default)]
pub struct PaneState {
    /// Marks the currently shown pane.
    shown: Pane,

    session_picker: SessionPicker,
    session_hub: Hub,
    timeline: Timeline,
    main_chat: MainChat,
    worker_chat: HashMap<WorkerId, WorkerChat>,
}

impl PaneState {
    pub fn new(initial: Pane) -> Self {
        Self {
            shown: initial,
            ..Default::default()
        }
    }

    pub fn zoom_out(&self) -> Option<Pane> {
        self.shown.zoom_out()
    }

    pub fn shown(&self) -> &Pane {
        &self.shown
    }

    pub fn show(&mut self, pane: Pane) {
        if pane == Pane::Timeline {
            self.timeline.on_show();
        }
        self.shown = pane;
    }

    /// Clear the text input and the choice selection of the main chat.
    pub fn clear_chat_input(&mut self) {
        self.main_chat.input.clear();
        self.main_chat.choice.reset();
    }

    /// Clear the choice selection of the main chat. The text input stays.
    pub fn reset_choice(&mut self) {
        self.main_chat.choice.reset();
    }

    pub fn set_chat_input(&mut self, text: String) {
        self.main_chat.input.text = text;
    }

    pub fn chat_input(&self) -> &str {
        &self.main_chat.input.text
    }

    pub fn picker_input(&self) -> &str {
        self.session_picker.input()
    }

    /// What Enter does to the choice panel of the main chat.
    pub fn choice_enter(&self, awaiting: &Awaiting) -> Option<&'static str> {
        self.main_chat.choice_enter(awaiting)
    }

    /// Open or close find in the shown chat pane.
    pub fn toggle_find(&mut self) {
        match &self.shown {
            Pane::Chat => self.main_chat.find.toggle(),
            Pane::Worker(id) => self
                .worker_chat
                .entry(id.clone())
                .or_insert_with(|| WorkerChat::new(id.clone()))
                .find
                .toggle(),
            _ => {}
        }
    }

    /// `true` while find is open in the shown chat pane.
    pub fn find_open(&self) -> bool {
        match &self.shown {
            Pane::Chat => self.main_chat.find.is_open(),
            Pane::Worker(id) => self
                .worker_chat
                .get(id)
                .is_some_and(|chat| chat.find.is_open()),
            _ => false,
        }
    }

    /// Close find in the shown chat pane. Returns false when it was not open.
    pub fn close_find(&mut self) -> bool {
        match &self.shown {
            Pane::Chat => self.main_chat.find.close(),
            Pane::Worker(id) => self
                .worker_chat
                .get_mut(id)
                .is_some_and(|chat| chat.find.close()),
            _ => false,
        }
    }

    pub fn on_action(&mut self, action: Action, data: &AppData) -> Option<Effect> {
        match &self.shown {
            Pane::SessionSelect => self.session_picker.on_action(action, data),
            Pane::SessionHub => self.session_hub.on_action(action, data),
            Pane::Campaign => None,
            Pane::Timeline => self.timeline.on_action(action, data),
            Pane::Chat => self.main_chat.on_action(action, data),
            Pane::Worker(worker_id) => self
                .worker_chat
                .entry(worker_id.clone())
                .or_insert_with(|| WorkerChat::new(worker_id.clone()))
                .on_action(action),
        }
    }

    pub fn render(&mut self, frame: &mut Frame, area: Rect, data: &AppData, focused: bool) {
        let mut spans = Vec::new();
        for bread in self.shown.breadcrumbs() {
            spans.push(bread.gray());
        }
        spans.push(self.shown.title().bold());

        let block = pane_block(
            itertools::intersperse(spans, MID_DOT.gray()).collect::<Vec<_>>(),
            focused,
        );
        let inner = block.inner(area);
        frame.render_widget(block, area);

        match &self.shown {
            Pane::SessionSelect => self.session_picker.render(frame, inner, data, focused),
            Pane::SessionHub => self.session_hub.render(frame, inner, data, focused),
            Pane::Campaign => {}
            Pane::Chat => self.main_chat.render(frame, inner, data, focused),
            Pane::Timeline => self.timeline.render(frame, inner, data),
            Pane::Worker(id) => self
                .worker_chat
                .entry(id.clone())
                .or_insert_with(|| WorkerChat::new(id.clone()))
                .render(frame, inner, data, focused),
        }
    }
}

fn pane_block<'a, T>(title: T, focused: bool) -> Block<'a>
where
    T: Into<Line<'a>>,
{
    Block::new()
        .title(title)
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(if focused { INTERACTIVE } else { Color::Gray }))
}
