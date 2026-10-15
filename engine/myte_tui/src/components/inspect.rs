//! Inspect: one lore entry of one campaign version, in the format of the `inspect` tool.

use myte_core::campaign::Campaign;
use myte_core::command::Query;
use myte_core::document::{Document, Print};
use myte_core::inspect::{Inspect, InspectArgs};
use myte_core::lore::LoreId;
use ratatui::prelude::*;

use crate::action::Action;
use crate::memo::Memo;
use crate::pane::LoreAnchor;
use crate::session::{CheckpointId, NodeId, SessionIdentity};
use crate::state::{AppData, Effect, ScrollState};
use crate::ui::wrap::wrap_and_tint;
use crate::ui::{draw_lines, markdown};

pub struct InspectView {
    scroll: ScrollState,
    /// The entry of the last render. A new entry starts at the top.
    shown: Option<LoreId>,
    lines: Memo<InspectKey, Vec<Line<'static>>>,
}

/// The campaign comes from a round node of the anchor checkpoint, or from its seed.
#[derive(PartialEq)]
struct InspectKey {
    session: SessionIdentity,
    checkpoint: CheckpointId,
    node: Option<NodeId>,
    id: LoreId,
    width: u16,
}

impl Default for InspectView {
    fn default() -> Self {
        Self {
            scroll: ScrollState::pager(),
            shown: None,
            lines: Memo::default(),
        }
    }
}

impl InspectView {
    pub fn on_action(&mut self, action: Action) -> Option<Effect> {
        if let Some(scroll) = action.pager_scroll() {
            self.scroll.process(scroll);
        }
        None
    }

    pub fn render(&mut self, frame: &mut Frame, area: Rect, data: &AppData, anchor: &LoreAnchor) {
        let id = &anchor.id;
        if self.shown.as_ref() != Some(id) {
            self.shown = Some(id.clone());
            self.scroll = ScrollState::pager();
        }
        let area = area.inner(Margin::new(1, 0));
        let session = &data.session;
        let key = InspectKey {
            session: session.identity(),
            checkpoint: anchor.checkpoint.clone(),
            node: anchor.node.clone(),
            id: id.clone(),
            width: area.width,
        };
        let campaign = session.campaign_at(&anchor.checkpoint, anchor.node.as_ref());
        let lines = self.lines.get(key, || match campaign {
            Some(campaign) => inspect_lines(campaign, id, area.width.into()),
            None => vec![Line::from(
                "This campaign version is gone: a newer round replaced it."
                    .dark_gray()
                    .italic(),
            )],
        });
        self.scroll.readjust(area.height, lines.len());
        draw_lines(frame, area, lines.iter().skip(self.scroll.offset));
    }
}

/// The `inspect` tool output for `id`, rendered as markdown.
pub fn inspect_lines(campaign: &Campaign, id: &LoreId, width: usize) -> Vec<Line<'static>> {
    let args = InspectArgs { id: id.clone() };
    let inspection = Inspect
        .query(args, campaign)
        .unwrap_or_else(|never| match never {});
    let mut doc = Document::new();
    inspection.print(&mut doc);
    let md = doc.render_markdown(0);
    wrap_and_tint(markdown::render(&md, width), width, Style::default())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::Session;
    use crate::testing::{app_data, draw, lorebook, text};

    fn render(view: &mut InspectView, data: &AppData, id: &LoreId) -> String {
        let anchor = LoreAnchor::head(&data.session, id.clone());
        text(&draw(60, 20, |frame| {
            view.render(frame, frame.area(), data, &anchor)
        }))
    }

    #[test]
    fn shows_the_entry_and_follows_the_id() {
        let (campaign, ferryman, bell) = lorebook();
        let data = app_data(Session::new(Box::new(campaign)));
        let mut view = InspectView::default();
        let screen = render(&mut view, &data, &ferryman);
        assert!(screen.contains("Brannoc"), "{screen}");
        assert!(screen.contains("A tired ferryman."), "{screen}");
        let screen = render(&mut view, &data, &bell);
        assert!(screen.contains("It rings at the crossing."), "{screen}");
        assert!(!screen.contains("Brannoc"), "{screen}");
    }

    #[test]
    fn a_missing_entry_says_so() {
        let (_, ferryman, _) = lorebook();
        let data = app_data(Session::default());
        let screen = render(&mut InspectView::default(), &data, &ferryman);
        assert!(screen.contains("No lore entry with ID"), "{screen}");
    }
}
