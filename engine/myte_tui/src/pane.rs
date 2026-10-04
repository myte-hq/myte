use std::collections::HashMap;

use myte_dm::tools::WorkerId;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style, Stylize};
use ratatui::text::Line;
use ratatui::widgets::{Block, BorderType, Borders};

use crate::action::Action;
use crate::components::chat::{MainChat, WorkerChat};
use crate::state::{AppData, AppEffect};
use crate::ui::MID_DOT;

/// Pane identifier, used to select pane component + data source.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Pane {
    /// Tracing output
    ConsoleLog,
    /// Session picker - replace loaded session or create new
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
            Pane::ConsoleLog => "Console Log",
            Pane::SessionSelect => "Sessions",
            Pane::SessionHub => "Checkpoints",
            Pane::Chat => "Chat",
            Pane::Campaign => "Campaign",
            Pane::Timeline => "Timeline",
            Pane::Worker(..) => "Worker Output",
        }
    }

    pub fn breadcrumbs(&self) -> &'static [&'static str] {
        match self {
            Pane::ConsoleLog => &[],
            Pane::SessionSelect => &[],
            Pane::SessionHub => &["Sessions"],
            Pane::Chat | Pane::Campaign | Pane::Timeline => &["Sessions", "Checkpoints"],
            Pane::Worker(..) => &["Sessions", "Checkpoints", "Timeline"],
        }
    }

    pub fn zoom_out(&self) -> Option<Pane> {
        match self {
            Pane::ConsoleLog => None,
            Pane::SessionSelect => None,
            Pane::SessionHub => Some(Pane::SessionSelect),
            Pane::Campaign | Pane::Chat | Pane::Timeline => Some(Pane::SessionHub),
            Pane::Worker(..) => Some(Pane::Timeline),
        }
    }

    pub fn create_component(&self) -> PaneComponent {
        match self {
            Pane::ConsoleLog => PaneComponent::ConsoleLog(),
            Pane::SessionSelect => PaneComponent::SessionSelect(),
            Pane::SessionHub => PaneComponent::SessionHub(),
            Pane::Campaign => PaneComponent::Campaign(),
            Pane::Timeline => PaneComponent::Timeline(),
            Pane::Chat => PaneComponent::Chat(MainChat::new()),
            Pane::Worker(worker_id) => PaneComponent::Worker(WorkerChat::new(worker_id.clone())),
        }
    }
}

/// Encapsulates state and behaviour definitions for a [`Pane`].
/// Acts as an internal dispatch over code in ui modules.
enum PaneComponent {
    ConsoleLog(),
    SessionSelect(),
    SessionHub(),
    Campaign(),
    Timeline(),
    Chat(MainChat),
    Worker(WorkerChat),
}

impl PaneComponent {
    /// Identity of this pane component.
    pub fn pane(&self) -> Pane {
        match self {
            PaneComponent::ConsoleLog(..) => Pane::ConsoleLog,
            PaneComponent::SessionSelect(..) => Pane::SessionSelect,
            PaneComponent::SessionHub(..) => Pane::SessionHub,
            PaneComponent::Campaign(..) => Pane::Campaign,
            PaneComponent::Chat(..) => Pane::Chat,
            PaneComponent::Timeline(..) => Pane::Timeline,
            PaneComponent::Worker(chat) => Pane::Worker(chat.target.clone()),
        }
    }

    fn on_action(&mut self, action: Action) -> Option<AppEffect> {
        match self {
            PaneComponent::ConsoleLog() => todo!(),
            PaneComponent::SessionSelect() => todo!(),
            PaneComponent::SessionHub() => todo!(),
            PaneComponent::Campaign() => todo!(),
            PaneComponent::Chat(chat) => todo!(),
            PaneComponent::Timeline() => todo!(),
            PaneComponent::Worker(chat) => todo!(),
        }
    }

    fn render(&mut self, frame: &mut Frame, area: Rect, data: &AppData, focused: bool) {
        match self {
            PaneComponent::ConsoleLog() => todo!(),
            PaneComponent::SessionSelect() => todo!(),
            PaneComponent::SessionHub() => todo!(),
            PaneComponent::Campaign() => todo!(),
            PaneComponent::Chat(chat) => chat.render(frame, area, data, focused),
            PaneComponent::Timeline() => todo!(),
            PaneComponent::Worker(chat) => chat.render(frame, area, data),
        }
    }
}

/// Tracks the currently shown pane and holds components alive for all opened panes to keep state around.
pub struct PaneState {
    /// Component objects for open panes.
    /// Pane state is kept to make navigation smooth.
    open: HashMap<Pane, PaneComponent>,
    /// Marks the currently shown pane.
    show: Pane,
}

impl PaneState {
    pub fn new(initial: &Pane) -> Self {
        let open = HashMap::from([(initial.clone(), initial.create_component())]);
        let show = initial.clone();
        Self { open, show }
    }

    pub fn zoom_out(&self) -> Option<Pane> {
        self.show.zoom_out()
    }

    fn get_component_mut(&mut self) -> &mut PaneComponent {
        self.open
            .entry(self.show.clone())
            .or_insert(self.show.create_component())
    }

    pub fn show(&mut self, pane: Pane) {
        self.show = pane;
    }

    pub fn on_action(&mut self, action: Action) -> Option<AppEffect> {
        self.get_component_mut().on_action(action)
    }

    pub fn render(&mut self, frame: &mut Frame, area: Rect, data: &AppData, focused: bool) {
        let mut spans = Vec::new();
        for bread in self.show.breadcrumbs() {
            spans.push(bread.gray());
        }
        spans.push(self.show.title().bold());

        let block = pane_block(
            itertools::intersperse(spans, MID_DOT.gray()).collect::<Vec<_>>(),
            focused,
        );
        let inner = block.inner(area);
        frame.render_widget(block, area);
        self.get_component_mut().render(frame, inner, data, focused);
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
