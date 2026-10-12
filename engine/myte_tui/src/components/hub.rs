use std::time::Duration;

use humantime::format_duration;
use jiff::Timestamp;
use myte_core::campaign::Campaign;
use myte_core::document::Document;
use myte_core::entry::Categorize;
use myte_core::rule::HouseRule;
use myte_core::view::{self, Stats};
use myte_dm::message::{Message, UserContent};
use myte_dm::session::GameMode;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Style, Stylize};
use ratatui::text::{Line, Span, Text, ToSpan};
use ratatui::widgets::Paragraph;

use crate::action::Action;
use crate::pane::Pane;
use crate::session::Checkpoint;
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
    pub fn on_action(&mut self, action: Action, _data: &AppData) -> Option<Effect> {
        match action {
            Action::Scroll(scroll) => {
                self.scroll.process(scroll);
                None
            }
            Action::Submit => Some(Effect::Show(Pane::Chat)),
            _ => None,
        }
    }

    pub fn render(&mut self, frame: &mut Frame, area: Rect, data: &AppData, _focused: bool) {
        let mut lines = Vec::new();

        if let Some((parent_id, parent)) = data.session.active_checkpoint_parent() {
            lines.extend(render_checkpoint(
                Some(vec![
                    "Parent Checkpoint".bold(),
                    " ".to_span(),
                    parent_id.as_str().magenta(),
                ]),
                parent,
                area.width.min(38),
            ));
        }

        let (active_id, active) = data.session.active_checkpoint();
        lines.extend(render_checkpoint(
            Some(vec![
                "Active Checkpoint".bold(),
                " ".to_span(),
                active_id.as_str().magenta(),
            ]),
            active,
            area.width.min(38),
        ));

        lines.push(Line::default());
        lines.extend(render_stats(data.session.active_campaign(), area.width));
        lines.push(Line::default());
        lines.extend(render_overview(data.session.active_campaign(), area.width));
        self.scroll.readjust(area.height, lines.len() as u16);
        frame.render_widget(Paragraph::new(lines).scroll((self.scroll.offset, 0)), area);
    }
}

fn render_stats(campaign: &Campaign, width: u16) -> Vec<Line<'static>> {
    fn line(counts: impl IntoIterator<Item = (usize, String, String)>) -> Line<'static> {
        let mut spans = Vec::new();
        for (count, singular, plural) in counts {
            if !spans.is_empty() {
                spans.push(" · ".dark_gray());
            }
            spans.push(if count == 0 {
                count.gray()
            } else {
                count.cyan().bold()
            });
            spans.push(format!(" {}", if count == 1 { singular } else { plural }).gray());
        }
        Line::from(spans)
    }

    let stats = Stats::of(campaign);
    let lore = stats.lore.map(|(kind, count)| {
        let name = kind.category().name();
        (count, name.to_string(), name.plural().to_string())
    });
    let rules_name = HouseRule::CATEGORY.name();
    let rest = [
        (
            stats.house_rules,
            rules_name.to_string(),
            rules_name.plural().to_string(),
        ),
        (
            stats.location_links,
            "location link".to_string(),
            "location links".to_string(),
        ),
        (
            stats.locations_in_regions,
            "location in a region".to_string(),
            "locations in regions".to_string(),
        ),
    ];

    bordered_lines(
        Text::from(vec![line(lore), line(rest)]),
        width as usize,
        Some(vec!["Campaign Stats".bold()]),
        Style::default().gray(),
        Style::default(),
    )
}

fn render_overview(campaign: &Campaign, width: u16) -> Vec<Line<'static>> {
    let mut doc = Document::new();
    view::brief(campaign, &mut doc);
    view::house_rules(campaign, &mut doc);
    let md = doc.render_markdown(0);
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
    checkpoint: &'a Checkpoint,
    width: u16,
) -> Vec<Line<'a>> {
    let mut lines = Vec::new();

    let age = {
        let elapsed = Timestamp::now().duration_since(checkpoint.created_at);
        format_duration(Duration::from_secs(elapsed.as_secs() as u64)).to_string()
    };

    lines.push(Line::from(vec![format!("{age} ago").gray()]));

    lines.push(Line::from(vec![
        "Mode: ".gray(),
        match &checkpoint.mode {
            GameMode::Edit => "Editing Campaign".cyan(),
            GameMode::Play => "In Play".green(),
        },
    ]));

    let _num_nodes = checkpoint.nodes.len();
    let num_edits = checkpoint
        .nodes
        .iter()
        .filter(|n| n.campaign.is_some())
        .count();

    lines.push(if num_edits == 0 {
        Line::from("No campaign edits".green())
    } else {
        Line::from(vec![
            num_edits.green().bold(),
            (if num_edits == 1 {
                " campaign edit"
            } else {
                " campaign edits"
            })
            .gray(),
        ])
    });
    let num_exchanges = checkpoint
        .chat(None)
        .iter()
        .filter(|msg| match msg {
            Message::User { content } => content
                .iter()
                .any(|c| matches!(c, UserContent::Text { .. })),
            _ => false,
        })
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
