//! Inspect: one lore entry of one campaign version, in the format of the `inspect` tool.

use myte_core::Campaign;
use myte_core::campaign::lore::LoreId;
use myte_core::command::Query;
use myte_core::document::{Document, Print};
use myte_core::inspect::{Inspect, InspectArgs};
use ratatui::prelude::*;

use crate::action::Action;
use crate::memo::Memo;
use crate::pane::LoreAnchor;
use crate::session::{CheckpointId, NodeId, SessionIdentity};
use crate::state::{AppData, Effect, ScrollState};
use crate::ui::{COLUMN_WIDTH, column, draw_lines, markdown};

pub struct InspectView {
    scroll: ScrollState,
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
            lines: Memo::default(),
        }
    }
}

impl InspectView {
    /// Start at the top.
    pub fn on_show(&mut self) {
        self.scroll = ScrollState::pager();
    }

    pub fn on_action(&mut self, action: Action) -> Option<Effect> {
        if let Some(scroll) = action.pager_scroll() {
            self.scroll.process(scroll);
        }
        None
    }

    pub fn render(&mut self, frame: &mut Frame, area: Rect, data: &AppData, anchor: &LoreAnchor) {
        let id = &anchor.id;
        let area = column(area.inner(Margin::new(1, 0)), COLUMN_WIDTH);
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
    let inspection = Inspect::default()
        .query(args, campaign)
        .unwrap_or_else(|never| match never {});
    let mut doc = Document::new();
    inspection.print(&mut doc);
    let md = doc.render_markdown(0);
    markdown::wrapped(&md, width, Style::default())
}
