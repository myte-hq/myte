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
use crate::components::agents::Agents;
use crate::components::chat::{Draft, MainChat, WorkerChat};
use crate::components::hub::Hub;
use crate::components::inspect::InspectView;
use crate::components::timeline::Timeline;
use crate::memo::Memo;
use crate::session::{CheckpointId, NodeId, Session, SessionIdentity};
use crate::state::{AppData, Effect};
use crate::ui::{INTERACTIVE, MID_DOT};

pub mod status;

pub use status::ViewStatus;

/// Pane identifier, used to select pane component + data source.
///
/// Each pane holds its anchor: the thing it shows. The anchor stays when the session
/// cursor moves, so the pane history gives back the exact view. The checkpoint of the
/// anchor is the viewed checkpoint, see [`Pane::checkpoint`].
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Pane {
    /// The viewed checkpoint with its parent and children, and its campaign.
    Hub(CheckpointId),
    /// One lore entry of one campaign version.
    Inspect(LoreAnchor),
    /// Read-only table of the rounds of a checkpoint: one row per event,
    /// one column per agent.
    Timeline(CheckpointId),
    /// The agents of all rounds of a checkpoint as a tree, with the chat of the selected agent.
    Agents(CheckpointId),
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
    /// The entry in the active campaign of `checkpoint`.
    pub fn head(session: &Session, checkpoint: &CheckpointId, id: LoreId) -> Self {
        Self {
            checkpoint: checkpoint.clone(),
            node: (session.tree.get(checkpoint))
                .and_then(|checkpoint| checkpoint.active_campaign_node())
                .cloned(),
            id,
        }
    }
}

impl Pane {
    /// The viewed checkpoint. Views read it. Writes move the cursor to it first.
    pub fn checkpoint(&self) -> &CheckpointId {
        match self {
            Pane::Hub(id)
            | Pane::Timeline(id)
            | Pane::Agents(id)
            | Pane::Chat(id)
            | Pane::Worker(id, _) => id,
            Pane::Inspect(anchor) => &anchor.checkpoint,
        }
    }

    pub fn title(&self) -> &'static str {
        match self {
            Pane::Hub(..) => "Hub",
            Pane::Inspect(..) => "Inspect",
            Pane::Timeline(..) => "Timeline",
            Pane::Agents(..) => "Agents",
            Pane::Chat(..) => "Chat",
            Pane::Worker(..) => "Worker Output",
        }
    }

    pub fn breadcrumbs(&self) -> &'static [&'static str] {
        match self {
            Pane::Hub(..) => &[],
            Pane::Chat(..) | Pane::Inspect(..) | Pane::Timeline(..) | Pane::Agents(..) => &["Hub"],
            Pane::Worker(..) => &["Hub", "Agents"],
        }
    }

    /// The parent pane: the agents for a worker chat, else the hub. `None` on the hub.
    pub fn zoom_out(&self) -> Option<Pane> {
        match self {
            Pane::Hub(..) => None,
            Pane::Worker(anchor, _) => Some(Pane::Agents(anchor.clone())),
            Pane::Inspect(..) | Pane::Chat(..) | Pane::Timeline(..) | Pane::Agents(..) => {
                Some(Pane::Hub(self.checkpoint().clone()))
            }
        }
    }
}

/// The selected agent of each checkpoint, shared by the timeline and the agents pane.
/// A checkpoint with no entry selects the master. Only user actions write here: a view that
/// cannot show the selected worker shows the master selected, and keeps the entry.
#[derive(Default)]
pub struct AgentSelection(HashMap<CheckpointId, WorkerId>);

impl AgentSelection {
    pub fn get(&self, checkpoint: &CheckpointId) -> Option<&WorkerId> {
        self.0.get(checkpoint)
    }

    /// Select `worker` on `checkpoint`. `None` selects the master.
    pub fn set(&mut self, checkpoint: &CheckpointId, worker: Option<WorkerId>) {
        match worker {
            Some(worker) => self.0.insert(checkpoint.clone(), worker),
            None => self.0.remove(checkpoint),
        };
    }
}

/// The most panes that each history stack remembers. The oldest pane goes first.
const HISTORY: usize = 64;

/// Tracks the currently shown pane and holds the internal component state of all panes.
///
/// The pane history is separate from zoom out: Esc goes to the parent pane, Back goes to
/// the pane shown before. Each change of pane adds to the history, a zoom out too.
/// A step to another checkpoint in the hub replaces the shown pane, see [`PaneState::replace`].
pub struct PaneState {
    /// Marks the currently shown pane.
    shown: Pane,
    /// The panes shown before, newest last.
    back: Vec<Pane>,
    /// The panes left with Back, newest last. A new pane clears them.
    forward: Vec<Pane>,

    hub: Hub,
    inspect: InspectView,
    timeline: Timeline,
    agents: Agents,
    selection: AgentSelection,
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
            back: Vec::new(),
            forward: Vec::new(),
            hub: Hub::default(),
            inspect: InspectView::default(),
            timeline: Timeline::default(),
            agents: Agents::default(),
            selection: AgentSelection::default(),
            main_chat: MainChat::default(),
            worker_chat: HashMap::new(),
            same_entry: Memo::default(),
        }
    }

    pub fn zoom_out(&self) -> Option<Pane> {
        self.shown.zoom_out()
    }

    pub fn shown(&self) -> &Pane {
        &self.shown
    }

    /// Move the anchor of a shown inspect view to the head campaign of its checkpoint, when
    /// the entry reads the same there. The move adds no history entry and keeps the scroll.
    /// Runs before each render and each action.
    pub fn sync(&mut self, session: &Session) {
        let Pane::Inspect(anchor) = &self.shown else {
            return;
        };
        let head = LoreAnchor::head(session, &anchor.checkpoint, anchor.id.clone());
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
        status::status(&self.shown, session)
    }

    /// Undo and redo run only on a current view that undo cannot make stale. Undo changes
    /// the head campaign, so an inspect view would go stale and then block the redo.
    /// They act on the viewed checkpoint.
    pub fn allows_undo(&self, session: &Session) -> bool {
        !matches!(self.shown, Pane::Inspect(..)) && self.status(session).is_current()
    }

    /// The pane that Tab shows: the agents for a timeline, else the timeline. The two views
    /// share the selection, and a chat selects its agent when it shows.
    pub fn toggle_agent_view(&self) -> Option<Pane> {
        match &self.shown {
            Pane::Timeline(anchor) => Some(Pane::Agents(anchor.clone())),
            Pane::Hub(anchor)
            | Pane::Agents(anchor)
            | Pane::Chat(anchor)
            | Pane::Worker(anchor, _) => Some(Pane::Timeline(anchor.clone())),
            Pane::Inspect(..) => None,
        }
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

    /// Show `pane` in place of the shown pane, with no history entry.
    pub fn replace(&mut self, pane: Pane) {
        self.enter(pane);
    }

    /// Show `pane`. A pane other than the shown one starts with a fresh scroll:
    /// a pager at the top, a chat, a timeline or the agents at the bottom.
    /// A chat selects its agent, see [`AgentSelection`].
    fn enter(&mut self, pane: Pane) {
        match &pane {
            Pane::Chat(anchor) => self.selection.set(anchor, None),
            Pane::Worker(anchor, id) => self.selection.set(anchor, Some(id.clone())),
            _ => {}
        }
        if pane != self.shown {
            match &pane {
                Pane::Hub(..) => {}
                Pane::Inspect(..) => self.inspect.on_show(),
                Pane::Timeline(..) => self.timeline.on_show(),
                Pane::Agents(..) => self.agents.on_show(),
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

    /// Forget the chat draft of a checkpoint: its text input and its choice selection.
    pub fn clear_draft(&mut self, checkpoint: &CheckpointId) {
        self.main_chat.forget(checkpoint);
    }

    /// Forget each view of a deleted checkpoint: its draft, its agent selection and its
    /// panes in the history. A shown view of it gives way to `fallback`, with no history entry.
    /// Back and Forward never step to the shown pane or show one pane twice in a row.
    pub fn forget(&mut self, checkpoint: &CheckpointId, fallback: Pane) {
        self.clear_draft(checkpoint);
        self.selection.set(checkpoint, None);
        if self.shown.checkpoint() == checkpoint {
            self.close_find();
            self.enter(fallback);
        }
        for stack in [&mut self.back, &mut self.forward] {
            stack.retain(|pane| pane.checkpoint() != checkpoint);
            stack.dedup();
            if stack.last() == Some(&self.shown) {
                stack.pop();
            }
        }
    }

    /// Clear the choice selection of a checkpoint. The text input stays.
    pub fn reset_choice(&mut self, checkpoint: &CheckpointId) {
        self.main_chat.draft_mut(checkpoint).choice.reset();
    }

    pub fn set_chat_input(&mut self, checkpoint: &CheckpointId, text: String) {
        self.main_chat.draft_mut(checkpoint).input.text = text;
    }

    /// The typed chat text of a checkpoint.
    pub fn chat_input(&self, checkpoint: &CheckpointId) -> &str {
        self.main_chat
            .draft(checkpoint)
            .map_or("", |draft| &draft.input.text)
    }

    /// What Enter does to the choice panel in the chat of a checkpoint.
    pub fn choice_enter(
        &self,
        checkpoint: &CheckpointId,
        awaiting: &Awaiting,
    ) -> Option<&'static str> {
        match self.main_chat.draft(checkpoint) {
            Some(draft) => draft.choice_enter(awaiting),
            None => Draft::default().choice_enter(awaiting),
        }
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
            Pane::Hub(anchor) => self.hub.on_action(action, data, anchor),
            Pane::Inspect(..) => self.inspect.on_action(action),
            Pane::Timeline(anchor) => {
                (self.timeline).on_action(action, data, anchor, &mut self.selection)
            }
            Pane::Agents(anchor) => {
                (self.agents).on_action(action, data, anchor, &mut self.selection)
            }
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
            Pane::Hub(anchor) => self.hub.render(frame, inner, data, anchor),
            Pane::Inspect(anchor) => self.inspect.render(frame, inner, data, anchor),
            Pane::Chat(anchor) => self.main_chat.render(frame, inner, data, anchor, focused),
            Pane::Timeline(anchor) => {
                (self.timeline).render(frame, inner, data, anchor, &self.selection)
            }
            Pane::Agents(anchor) => {
                (self.agents).render(frame, inner, data, anchor, &self.selection)
            }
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

    fn hub() -> Pane {
        Pane::Hub(CheckpointId::from("a".to_string()))
    }

    fn panes() -> PaneState {
        PaneState::new(hub())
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
        assert_eq!(panes.shown(), &hub());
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
        assert_eq!(panes.shown(), &hub());
    }

    #[test]
    fn showing_the_shown_pane_adds_nothing() {
        let mut panes = panes();
        panes.show(hub());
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
        panes.show(hub());
        panes.show(chat);
        assert!(!scrolled(&panes));
    }

    #[test]
    fn a_chat_selects_its_agent_and_a_worker_zooms_out_to_the_agents() {
        let anchor = CheckpointId::from("a".to_string());
        let scout = WorkerId::new();
        let mut panes = panes();
        panes.show(Pane::Worker(anchor.clone(), scout.clone()));
        assert_eq!(panes.selection.get(&anchor), Some(&scout));
        assert_eq!(panes.zoom_out(), Some(Pane::Agents(anchor.clone())));
        assert_eq!(Pane::Agents(anchor.clone()).zoom_out(), Some(hub()));
        panes.show(chat());
        assert_eq!(panes.selection.get(&anchor), None);
    }

    #[test]
    fn each_checkpoint_keeps_its_own_selection() {
        let (a, b) = (
            CheckpointId::from("a".to_string()),
            CheckpointId::from("b".to_string()),
        );
        let scout = WorkerId::new();
        let mut panes = panes();
        panes.show(Pane::Worker(a.clone(), scout.clone()));
        panes.show(Pane::Chat(b.clone()));
        assert_eq!(panes.selection.get(&a), Some(&scout));
        assert_eq!(panes.selection.get(&b), None);
    }

    #[test]
    fn forget_drops_the_views_of_a_checkpoint() {
        let other = Pane::Hub(CheckpointId::from("b".to_string()));
        let other_chat = Pane::Chat(CheckpointId::from("b".to_string()));
        let mut panes = PaneState::new(other.clone());
        panes.show(hub());
        panes.show(other_chat.clone());
        panes.show(timeline());
        panes.show(other.clone());
        panes.back();
        panes.set_chat_input(hub().checkpoint(), "draft".to_string());

        panes.forget(hub().checkpoint(), other.clone());

        assert_eq!(panes.shown(), &other);
        assert_eq!(panes.chat_input(hub().checkpoint()), "");
        assert!(!panes.forward(), "forward held only the fallback");
        assert!(panes.back());
        assert_eq!(panes.shown(), &other_chat);
        assert!(panes.back());
        assert_eq!(panes.shown(), &other);
        assert!(!panes.back());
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
