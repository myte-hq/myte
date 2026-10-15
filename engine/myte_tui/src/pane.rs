use std::collections::HashMap;

use myte_core::lore::LoreId;
use myte_core::text::Label;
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
use crate::components::inspect::InspectView;
use crate::components::session_picker::SessionPicker;
use crate::components::timeline::Timeline;
use crate::memo::Memo;
use crate::session::{CheckpointId, NodeId, Session, SessionIdentity};
use crate::state::{AppData, Effect};
use crate::ui::{INTERACTIVE, MID_DOT};

pub mod status;

pub use status::{Jump, ViewStatus};

/// Pane identifier, used to select pane component + data source.
///
/// Each pane that shows session content holds its anchor: the thing it shows. The anchor
/// stays when the session cursor moves, so the pane history gives back the exact view.
#[derive(Debug, Default, Clone, PartialEq, Eq, Hash)]
pub enum Pane {
    /// Session picker - replace loaded session or create new
    #[default]
    SessionSelect,
    /// Session hub view - shows session stats and lists checkpoints.
    SessionHub,
    /// One lore entry of one campaign version.
    Inspect(LoreAnchor),
    /// Read-only table of the rounds of a checkpoint: one row per event,
    /// one column per agent.
    Timeline(CheckpointId),
    /// Master agent chat of a checkpoint.
    Chat(CheckpointId),
    /// Full worker chat history, on the checkpoint that ran the worker.
    Worker(CheckpointId, WorkerId),
}

/// A lore entry in one campaign version. A checkpoint and a node identify the version,
/// see [`crate::session::Checkpoint::campaign_at`]. Nodes never change after they are made.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct LoreAnchor {
    pub checkpoint: CheckpointId,
    /// The node of the round that made the campaign. `None` names the seed.
    pub node: Option<NodeId>,
    pub id: LoreId,
}

impl LoreAnchor {
    /// The entry in the active campaign of the cursor checkpoint.
    pub fn head(session: &Session, id: LoreId) -> Self {
        let (checkpoint, active) = session.active_checkpoint();
        Self {
            checkpoint: checkpoint.clone(),
            node: active.active_campaign_node().cloned(),
            id,
        }
    }
}

impl Pane {
    pub fn title(&self) -> &'static str {
        match self {
            Pane::SessionSelect => "Sessions",
            Pane::SessionHub => "Hub",
            Pane::Inspect(..) => "Inspect",
            Pane::Timeline(..) => "Timeline",
            Pane::Chat(..) => "Chat",
            Pane::Worker(..) => "Worker Output",
        }
    }

    pub fn breadcrumbs(&self) -> &'static [&'static str] {
        match self {
            Pane::SessionSelect => &[],
            Pane::SessionHub => &["Session"],
            Pane::Chat(..) | Pane::Inspect(..) | Pane::Timeline(..) | Pane::Worker(..) => {
                &["Session", "Hub"]
            }
        }
    }

    pub fn zoom_out(&self) -> Option<Pane> {
        match self {
            Pane::SessionSelect => None,
            Pane::SessionHub => Some(Pane::SessionSelect),
            Pane::Inspect(..) | Pane::Chat(..) | Pane::Timeline(..) | Pane::Worker(..) => {
                Some(Pane::SessionHub)
            }
        }
    }
}

/// The most panes that each history stack remembers. The oldest pane goes first.
const HISTORY: usize = 64;

/// Tracks the currently shown pane and holds the internal component state of all panes.
///
/// The pane history is separate from zoom out: Esc goes to the parent pane, Back goes to
/// the pane shown before. Each change of pane adds to the history, a zoom out too.
#[derive(Default)]
pub struct PaneState {
    /// Marks the currently shown pane.
    shown: Pane,
    /// The panes shown before, newest last.
    back: Vec<Pane>,
    /// The panes left with Back, newest last. A new pane clears them.
    forward: Vec<Pane>,

    session_picker: SessionPicker,
    session_hub: Hub,
    inspect: InspectView,
    timeline: Timeline,
    main_chat: MainChat,
    worker_chat: HashMap<WorkerId, WorkerChat>,
    /// Whether the inspected entry reads the same in its anchor campaign and in the head
    /// campaign, keyed by the session, the anchor and the head. See [`PaneState::sync`].
    same_entry: Memo<(SessionIdentity, LoreAnchor, LoreAnchor), bool>,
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

    /// Move the anchor of a shown inspect view to the head campaign, when the entry reads
    /// the same there. The move adds no history entry and keeps the scroll.
    /// Runs before each render and each action.
    pub fn sync(&mut self, session: &Session) {
        let Pane::Inspect(anchor) = &self.shown else {
            return;
        };
        let head = LoreAnchor::head(session, anchor.id.clone());
        if *anchor == head {
            return;
        }
        let key = (session.identity(), anchor.clone(), head.clone());
        let same = *self
            .same_entry
            .get(key, || status::same_inspection(session, anchor));
        if same {
            self.shown = Pane::Inspect(head);
        }
    }

    /// See [`ViewStatus`].
    pub fn status(&self, session: &Session) -> ViewStatus {
        status::status(&self.shown, session, self.session_hub.selection(session))
    }

    /// Undo and redo run only on a current view that undo cannot make stale. Undo changes
    /// the head campaign, so an inspect view would go stale and then block the redo.
    pub fn allows_undo(&self, session: &Session) -> bool {
        !matches!(self.shown, Pane::Inspect(..)) && self.status(session).is_current()
    }

    /// The pane that Tab shows: the timeline of the hub selection, the timeline of a chat
    /// with the agent of the chat selected, or the chat of the agent selected in a timeline.
    pub fn toggle_timeline(&mut self, data: &AppData) -> Option<Pane> {
        match &self.shown {
            Pane::SessionHub => Some(Pane::Timeline(
                self.session_hub.selection(&data.session).clone(),
            )),
            Pane::Chat(anchor) => {
                self.timeline.select_agent(data, anchor, None);
                Some(Pane::Timeline(anchor.clone()))
            }
            Pane::Worker(anchor, id) => {
                self.timeline.select_agent(data, anchor, Some(id));
                Some(Pane::Timeline(anchor.clone()))
            }
            Pane::Timeline(anchor) => Some(self.timeline.chat(data, anchor)),
            Pane::SessionSelect | Pane::Inspect(..) => None,
        }
    }

    /// Put the hub selection on the cursor.
    pub fn select_cursor(&mut self, session: &Session) {
        self.session_hub.select(session.cursor.clone());
    }

    pub fn show(&mut self, pane: Pane) {
        if pane != self.shown {
            remember(&mut self.back, self.shown.clone());
            self.forward.clear();
        }
        self.enter(pane);
    }

    /// Show the pane shown before. Returns false when there is none.
    pub fn back(&mut self) -> bool {
        let Some(pane) = self.back.pop() else {
            return false;
        };
        remember(&mut self.forward, self.shown.clone());
        self.enter(pane);
        true
    }

    /// Show the pane left with the last Back. Returns false when there is none.
    pub fn forward(&mut self) -> bool {
        let Some(pane) = self.forward.pop() else {
            return false;
        };
        remember(&mut self.back, self.shown.clone());
        self.enter(pane);
        true
    }

    /// Forget the pane history. The panes of one session mean nothing in another.
    pub fn clear_history(&mut self) {
        self.back.clear();
        self.forward.clear();
    }

    /// Show `pane`. A pane other than the shown one starts with a fresh scroll:
    /// a pager at the top, a chat or a timeline at the bottom.
    fn enter(&mut self, pane: Pane) {
        if pane != self.shown {
            match &pane {
                Pane::SessionSelect | Pane::SessionHub => {}
                Pane::Inspect(..) => self.inspect.on_show(),
                Pane::Timeline(..) => self.timeline.on_show(),
                Pane::Chat(..) => self.main_chat.on_show(),
                Pane::Worker(_, id) => self
                    .worker_chat
                    .entry(id.clone())
                    .or_insert_with(|| WorkerChat::new(id.clone()))
                    .on_show(),
            }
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
            Pane::Chat(..) => self.main_chat.find.toggle(),
            Pane::Worker(_, id) => self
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
            Pane::Chat(..) => self.main_chat.find.is_open(),
            Pane::Worker(_, id) => self
                .worker_chat
                .get(id)
                .is_some_and(|chat| chat.find.is_open()),
            _ => false,
        }
    }

    /// Close find in the shown chat pane. Returns false when it was not open.
    pub fn close_find(&mut self) -> bool {
        match &self.shown {
            Pane::Chat(..) => self.main_chat.find.close(),
            Pane::Worker(_, id) => self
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
            Pane::Inspect(..) => self.inspect.on_action(action),
            Pane::Timeline(anchor) => self.timeline.on_action(action, data, anchor),
            Pane::Chat(anchor) => self.main_chat.on_action(action, data, anchor),
            Pane::Worker(_, worker_id) => self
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
        if let Pane::Inspect(anchor) = &self.shown {
            let id = &anchor.id;
            let campaign = (data.session).campaign_at(&anchor.checkpoint, anchor.node.as_ref());
            spans.push(match campaign.and_then(|campaign| campaign.lore.find(id)) {
                Some(entry) => format!("{} {}", id.kind().icon(), entry.short_label()).magenta(),
                None => id.to_string().red(),
            });
        }

        let block = pane_block(
            itertools::intersperse(spans, MID_DOT.gray()).collect::<Vec<_>>(),
            focused,
            self.status(&data.session).tip(),
        );
        let inner = block.inner(area);
        frame.render_widget(block, area);

        match &self.shown {
            Pane::SessionSelect => self.session_picker.render(frame, inner, data, focused),
            Pane::SessionHub => self.session_hub.render(frame, inner, data, focused),
            Pane::Inspect(anchor) => self.inspect.render(frame, inner, data, anchor),
            Pane::Chat(anchor) => self.main_chat.render(frame, inner, data, anchor, focused),
            Pane::Timeline(anchor) => self.timeline.render(frame, inner, data, anchor),
            Pane::Worker(anchor, id) => self
                .worker_chat
                .entry(id.clone())
                .or_insert_with(|| WorkerChat::new(id.clone()))
                .render(frame, inner, data, anchor, focused),
        }
    }
}

fn remember(stack: &mut Vec<Pane>, pane: Pane) {
    if stack.len() == HISTORY {
        stack.remove(0);
    }
    stack.push(pane);
}

/// The border of a pane. A stale view shows its `tip` at the bottom right.
fn pane_block<'a, T>(title: T, focused: bool, tip: Option<Line<'a>>) -> Block<'a>
where
    T: Into<Line<'a>>,
{
    let block = Block::new()
        .title(title)
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(if focused { INTERACTIVE } else { Color::Gray }));
    match tip {
        Some(tip) => block.title_bottom(tip),
        None => block,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn panes() -> PaneState {
        PaneState::new(Pane::SessionHub)
    }

    fn chat() -> Pane {
        Pane::Chat(CheckpointId::from("a".to_string()))
    }

    fn timeline() -> Pane {
        Pane::Timeline(CheckpointId::from("a".to_string()))
    }

    #[test]
    fn back_and_forward_walk_the_shown_panes() {
        let mut panes = panes();
        panes.show(timeline());
        panes.show(chat());
        assert!(panes.back());
        assert_eq!(panes.shown(), &timeline());
        assert!(panes.back());
        assert_eq!(panes.shown(), &Pane::SessionHub);
        assert!(!panes.back());
        assert!(panes.forward());
        assert!(panes.forward());
        assert_eq!(panes.shown(), &chat());
        assert!(!panes.forward());
    }

    #[test]
    fn a_new_pane_clears_forward() {
        let mut panes = panes();
        panes.show(chat());
        panes.back();
        panes.show(timeline());
        assert!(!panes.forward());
        assert!(panes.back());
        assert_eq!(panes.shown(), &Pane::SessionHub);
    }

    #[test]
    fn showing_the_shown_pane_adds_nothing() {
        let mut panes = panes();
        panes.show(Pane::SessionHub);
        assert!(!panes.back());
    }

    #[test]
    fn a_new_pane_starts_at_the_bottom_of_its_chat() {
        let data = crate::testing::app_data(Session::default());
        let mut panes = panes();
        let chat = Pane::Chat(data.session.cursor.clone());
        let scrolled = |panes: &PaneState| !panes.main_chat.transcript().scroll().sticky;
        panes.show(chat.clone());
        panes.on_action(Action::Scroll(crate::action::Scroll::PageUp), &data);
        assert!(scrolled(&panes));

        panes.show(chat.clone());
        assert!(scrolled(&panes), "the shown pane keeps its scroll");
        panes.show(Pane::SessionHub);
        panes.show(chat);
        assert!(!scrolled(&panes));
    }

    #[test]
    fn the_history_drops_its_oldest_pane() {
        let mut panes = panes();
        for _ in 0..HISTORY {
            panes.show(chat());
            panes.show(timeline());
        }
        let mut steps = 0;
        while panes.back() {
            steps += 1;
        }
        assert_eq!(steps, HISTORY);
        assert_eq!(panes.shown(), &timeline());
    }
}
