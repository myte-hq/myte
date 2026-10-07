use std::time::Duration;

use humantime::format_duration;
use jiff::Timestamp;
use myte_core::campaign::Campaign;
use myte_core::document::Document;
use myte_core::views;
use myte_dm::message::Message;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Style, Stylize};
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::Paragraph;

use crate::action::Action;
use crate::pane::Pane;
use crate::session::{Checkpoint, CheckpointId, GameMode, Session};
use crate::state::{AppData, Effect, ScrollState};
use crate::ui::markdown;
use crate::ui::wrap::bordered_lines;

pub struct Hub {
    scroll: ScrollState,
}

impl Default for Hub {
    fn default() -> Self {
        Self {
            scroll: ScrollState::pager(),
        }
    }
}

impl Hub {
    pub fn on_action(&mut self, action: Action, data: &AppData) -> Option<Effect> {
        match action {
            Action::Scroll(scroll) => {
                self.scroll.process(scroll);
                None
            }
            Action::Submit => Some(Effect::Show(Pane::Chat)),
            _ => None,
        }
    }

    pub fn render(&mut self, frame: &mut Frame, area: Rect, data: &AppData, focused: bool) {
        let mut lines = Vec::new();
        lines.extend(render_checkpoint(
            Some(vec!["Active Checkpoint".bold()]),
            &data.session.cursor,
            data.session.active_checkpoint(),
            area.width.min(32),
        ));
        lines.push(Line::default());
        lines.extend(render_overview(data.session.active_campaign(), area.width));
        self.scroll.readjust(area.height, lines.len() as u16);
        frame.render_widget(Paragraph::new(lines).scroll((self.scroll.offset, 0)), area);
    }
}

fn render_overview(campaign: &Campaign, width: u16) -> Vec<Line<'static>> {
    let mut doc = Document::new();
    doc.campaign_view(&views::brief, campaign);
    doc.campaign_view(&views::house_rules, campaign);
    let md = doc.render_markdown(1);
    let text = markdown::render(&md);
    bordered_lines(
        text,
        width as usize,
        Some(vec!["Campaign Overview".bold()]),
        Style::default().gray(),
        Style::default(),
    )
}

fn render_checkpoint<'a>(
    label: Option<Vec<Span<'a>>>,
    id: &CheckpointId,
    checkpoint: &'a Checkpoint,
    width: u16,
) -> Vec<Line<'a>> {
    let mut lines = Vec::new();

    let age = {
        let elapsed = Timestamp::now().duration_since(checkpoint.created_at);
        format_duration(Duration::from_secs(elapsed.as_secs() as u64)).to_string()
    };

    lines.push(Line::from(vec![
        format!("#{id}").blue(),
        format!(", created {age} ago").gray(),
    ]));

    lines.push(Line::from(vec![
        "Mode: ".gray(),
        match &checkpoint.mode {
            GameMode::Edit => "Editing Campaign".cyan(),
        },
    ]));

    let num_nodes = checkpoint.nodes.len();
    let num_edits = checkpoint
        .nodes
        .iter()
        .filter(|n| n.campaign.is_some())
        .count();

    lines.push(Line::from(match (num_nodes, num_edits) {
        (nodes, edits) if num_nodes == 1 && num_edits == 1 => {
            vec![nodes.blue(), "node, ".gray(), edits.green(), " edit".gray()]
        }
        (nodes, edits) if num_nodes > 1 && num_edits == 1 => {
            vec![
                nodes.blue(),
                "nodes, ".gray(),
                edits.green(),
                " edit".gray(),
            ]
        }
        (nodes, edits) if num_nodes == 1 && num_edits > 1 => {
            vec![
                nodes.blue(),
                "nodes, ".gray(),
                edits.green(),
                " edits".gray(),
            ]
        }
        _ => vec!["Fresh".green()],
    }));
    let num_exchanges = checkpoint
        .chat(None)
        .iter()
        .filter(|msg| matches!(msg, Message::User { .. }))
        .count();

    lines.push(Line::from(vec![
        if num_exchanges == 0 {
            "No".gray()
        } else {
            num_exchanges.blue().bold()
        },
        if num_exchanges == 1 {
            " chat exchange"
        } else {
            " chat exchanges"
        }
        .gray(),
    ]));

    let num_commands = checkpoint.commands().len();
    lines.push(Line::from(vec![
        if num_commands == 0 {
            "No".gray()
        } else {
            num_commands.yellow().bold()
        },
        if num_commands == 1 {
            " command invoked"
        } else {
            " commands invoked"
        }
        .gray(),
    ]));

    let num_workers = checkpoint.workers().len();
    lines.push(Line::from(vec![
        if num_workers == 0 {
            "No".gray()
        } else {
            num_workers.magenta().bold()
        },
        if num_workers == 1 {
            " worker executed"
        } else {
            " workers executed"
        }
        .gray(),
    ]));

    bordered_lines(
        Text::from(lines),
        width as usize,
        label,
        Style::default().gray(),
        Style::default(),
    )
}
