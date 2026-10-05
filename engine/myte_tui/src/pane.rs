use std::collections::HashMap;

use myte_dm::tools::WorkerId;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style, Stylize};
use ratatui::text::Line;
use ratatui::widgets::{Block, BorderType, Borders};

use crate::action::Action;
use crate::components::chat::{MainChat, WorkerChat};
use crate::state::{AppData, Effect};
use crate::ui::MID_DOT;
use crate::ui::session_picker::SessionPicker;

/// Pane identifier, used to select pane component + data source.
#[derive(Debug, Default, Clone, PartialEq, Eq, Hash)]
pub enum Pane {
    /// Session picker - replace loaded session or create new
    #[default]
    SessionSelect,
    /// Session hub view - shows session stats and lists checkpoints.
    SessionHub,
    /// Browse campaign state
    Campaign,
    /// Browse worker and command timeline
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
            Pane::Chat => "Chat",
            Pane::Campaign => "Campaign",
            Pane::Timeline => "Timeline",
            Pane::Worker(..) => "Worker Output",
        }
    }

    pub fn breadcrumbs(&self) -> &'static [&'static str] {
        match self {
            Pane::SessionSelect => &[],
            Pane::SessionHub => &["Sessions"],
            Pane::Chat | Pane::Campaign | Pane::Timeline => &["Sessions", "Hub"],
            Pane::Worker(..) => &["Sessions", "Hub", "Timeline"],
        }
    }

    pub fn zoom_out(&self) -> Option<Pane> {
        match self {
            Pane::SessionSelect => None,
            Pane::SessionHub => Some(Pane::SessionSelect),
            Pane::Campaign | Pane::Chat | Pane::Timeline => Some(Pane::SessionHub),
            Pane::Worker(..) => Some(Pane::Timeline),
        }
    }
}

/// Tracks the currently shown pane and holds the internal component state of all panes.
#[derive(Default)]
pub struct PaneState {
    /// Marks the currently shown pane.
    shown: Pane,

    session_picker: SessionPicker,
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

    pub fn show(&mut self, pane: Pane) {
        self.shown = pane;
        if matches!(self.shown, Pane::SessionSelect) {
            self.session_picker.reload();
        }

    pub fn clear_chat_input(&mut self) {
        self.main_chat.input.clear();
    }

    fn get_worker_chat(&mut self, worker_id: &WorkerId) -> &mut WorkerChat {
        self.worker_chat
            .entry(worker_id.clone())
            .or_insert(WorkerChat::new(worker_id.clone()))
    }

    pub fn on_action(&mut self, action: Action, data: &AppData) -> Option<Effect> {
        match &self.shown {
            Pane::SessionSelect => self.session_picker.on_action(action, data),
            Pane::SessionHub => None,
            Pane::Campaign => None,
            Pane::Timeline => None,
            Pane::Chat => self.main_chat.on_action(action),
            Pane::Worker(worker_id) => self
                .worker_chat
                .entry(worker_id.clone())
                .or_insert(WorkerChat::new(worker_id.clone()))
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
            Pane::SessionHub => {}
            Pane::Campaign => {}
            Pane::Chat => self.main_chat.render(frame, inner, data, focused),
            Pane::Timeline => todo!(),
            Pane::Worker(id) => self
                .worker_chat
                .entry(id.clone())
                .or_insert(WorkerChat::new(id.clone()))
                .render(frame, inner, data),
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
        .border_style(Style::default().fg(if focused { Color::Blue } else { Color::Gray }))
}
