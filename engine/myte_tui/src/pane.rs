use std::collections::HashMap;

use myte_dm::tools::WorkerId;
use ratatui::Frame;
use ratatui::layout::Rect;

use crate::action::UserAction;
use crate::state::{AppData, AppEffect};

pub trait PaneComponent {
    fn on_user_action(&mut self, user_action: &UserAction) -> Option<AppEffect>;
    fn render(&self, frame: &mut Frame, area: Rect, data: &AppData);
}

/// Tracks the currently shown pane and holds components for all open panes.
pub struct PaneState {
    /// Component objects for each open pane.
    open: HashMap<Pane, Box<dyn PaneComponent>>,
    /// Marks the currently shown pane.
    show: Pane,
}

impl PaneState {
    pub fn new(initial: &Pane) -> Self {
        let mut open = HashMap::new();
        let show = initial.clone();
        open.insert(initial.clone(), initial.init_component());
        Self { open, show }
    }

    pub fn show(&mut self, pane: Pane) {
        if !self.open.contains_key(&pane) {
            self.open.insert(pane.clone(), pane.init_component());
        }
        self.show = pane;
    }

    pub fn shown_pane(&self) -> &Pane {
        &self.show
    }
}

/// Pane identifier, used to select pane component + data source.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Pane {
    /// Tracing output
    ConsoleLog,
    /// Session picker - replace loaded session or create new
    Sessions,
    /// Session hub view - shows session stats and lists checkpoints.
    Checkpoints,
    /// Browse campaign state
    Campaign,
    /// Master agent chat
    Chat,
    /// Worker and command timeline
    Timeline,
    /// View full worker chat history
    Worker(WorkerId),
}

impl Pane {
    pub fn title(&self) -> &'static str {
        match self {
            Pane::ConsoleLog => "Console Log",
            Pane::Sessions => "Sessions",
            Pane::Checkpoints => "Checkpoints",
            Pane::Chat => "Chat",
            Pane::Campaign => "Campaign",
            Pane::Timeline => "Timeline",
            Pane::Worker(..) => "Worker Output",
        }
    }

    pub fn breadcrumbs(&self) -> &'static [&'static str] {
        match self {
            Pane::ConsoleLog => &[],
            Pane::Sessions => &[],
            Pane::Checkpoints => &["Sessions"],
            Pane::Chat | Pane::Campaign | Pane::Timeline => &["Sessions", "Checkpoints"],
            Pane::Worker(..) => &["Sessions", "Checkpoints", "Timeline"],
        }
    }

    pub fn zoom_out(&self) -> Option<Pane> {
        match self {
            Pane::ConsoleLog => None,
            Pane::Sessions => None,
            Pane::Checkpoints => Some(Pane::Sessions),
            Pane::Campaign | Pane::Chat | Pane::Timeline => Some(Pane::Checkpoints),
            Pane::Worker(..) => Some(Pane::Timeline),
        }
    }

    pub fn init_component(&self) -> Box<dyn PaneComponent> {
        match self {
            Pane::ConsoleLog => todo!(),
            Pane::Sessions => todo!(),
            Pane::Checkpoints => todo!(),
            Pane::Campaign => todo!(),
            Pane::Chat => todo!(),
            Pane::Timeline => todo!(),
            Pane::Worker(worker_id) => todo!(),
        }
    }
}
