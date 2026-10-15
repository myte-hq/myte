use myte_core::campaign::Campaign;
use myte_core::document::Document;
use myte_core::entry::Categorize;
use myte_core::icons;
use myte_core::rule::HouseRule;
use myte_core::view::{self, Stats};
use myte_dm::message::{Message, UserContent};
use myte_dm::session::{Awaiting, GameMode};
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Style, Stylize};
use ratatui::text::{Line, Span, Text, ToSpan};
use ratatui::widgets::Paragraph;
use unicode_width::UnicodeWidthStr;

use crate::action::{Action, Edit, Select};
use crate::components::work_tree::{AgentTree, render_agent_tree};
use crate::memo::Memo;
use crate::pane::Pane;
use crate::session::{Checkpoint, CheckpointId, NodeId, NodesKey, Session, SessionIdentity};
use crate::state::{AppData, Effect, ScrollState};
use crate::ui::wrap::{bordered_inner, bordered_lines};
use crate::ui::{LEFT_RIGHT, SELECTED_BG, UP_DOWN, age, draw_lines, fit, markdown};

/// Width of the side column: the key panel, the checkpoint tree and the checkpoint card,
/// borders included.
const SIDE_WIDTH: u16 = 38;

/// Content width inside a bordered side panel.
const SIDE_INNER: usize = SIDE_WIDTH as usize - 4;

/// Widest tree lead before it gets cut from the left.
const MAX_LEAD: usize = 14;

/// The checkpoint tree and the panels of the selected checkpoint.
///
/// The campaign panels and the card counts are cached. Their keys hold every input:
/// see [`CampaignKey`] and [`NodesKey`]. The keys, the tree and the card text with its
/// age build at each draw. Debug builds check the cache, see [`Memo::get`].
pub struct Hub {
    scroll: ScrollState,
    /// The checkpoint under the tree selection. The selection browses the tree.
    /// Enter moves the session cursor to it.
    selected: Option<CheckpointId>,
    /// The session cursor at the last sync. When the cursor moves, the selection follows it.
    seen_cursor: Option<CheckpointId>,
    /// Which side panel the selection is in. Down past the last tree row enters the agents.
    focus: Focus,
    /// The row of the agent selection, see [`AgentTree`].
    agent: usize,
    /// The campaign stats and overview panels. The overview renders markdown.
    campaign: Memo<CampaignKey, Vec<Line<'static>>>,
    card: Memo<NodesKey, CardCounts>,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum Focus {
    #[default]
    Tree,
    Agents,
}

/// Identifies the campaign panels of a checkpoint: the campaign comes from a round node,
/// or from the seed of the checkpoint. Rounds and seeds never change. When the panels
/// show something new, add its inputs here.
#[derive(PartialEq)]
struct CampaignKey {
    session: SessionIdentity,
    checkpoint: CheckpointId,
    node: Option<NodeId>,
    width: u16,
    is_cursor: bool,
}

impl Default for Hub {
    fn default() -> Self {
        Self {
            scroll: ScrollState::pager(),
            selected: None,
            seen_cursor: None,
            focus: Focus::Tree,
            agent: 0,
            campaign: Memo::default(),
            card: Memo::default(),
        }
    }
}

impl Hub {
    /// The selected checkpoint. The selection snaps to the cursor when the cursor moved
    /// since the last call, or when the selected checkpoint is not in the tree.
    fn sync(&mut self, session: &Session) -> CheckpointId {
        if self.seen_cursor.as_ref() != Some(&session.cursor) {
            self.seen_cursor = Some(session.cursor.clone());
            self.selected = Some(session.cursor.clone());
        }
        match &self.selected {
            Some(id) if session.tree.contains_key(id) => id.clone(),
            _ => {
                self.selected = Some(session.cursor.clone());
                session.cursor.clone()
            }
        }
    }

    /// The checkpoint that the next sync selects, with no change to the hub.
    pub fn selection<'a>(&'a self, session: &'a Session) -> &'a CheckpointId {
        if self.seen_cursor.as_ref() != Some(&session.cursor) {
            return &session.cursor;
        }
        match &self.selected {
            Some(id) if session.tree.contains_key(id) => id,
            _ => &session.cursor,
        }
    }

    /// Put the tree selection on `id`.
    pub fn select(&mut self, id: CheckpointId) {
        self.selected = Some(id);
        self.focus = Focus::Tree;
    }

    /// Keep the agent selection inside the agent tree of `data`.
    fn sync_agents(&mut self, agents: Option<&AgentTree>) {
        let count = agents.map_or(0, |tree| tree.rows.len());
        if count == 0 {
            self.focus = Focus::Tree;
        }
        self.agent = self.agent.min(count.saturating_sub(1));
    }

    pub fn on_action(&mut self, action: Action, data: &AppData) -> Option<Effect> {
        let session = &data.session;
        let selected = self.sync(session);
        let agents = AgentTree::of(data, &selected);
        self.sync_agents(agents.as_ref());
        if let (Focus::Agents, Some(agents)) = (self.focus, &agents) {
            match action {
                Action::Select(Select::Up | Select::Prev) if self.agent == 0 => {
                    self.focus = Focus::Tree
                }
                Action::Select(Select::Up | Select::Prev) => self.agent -= 1,
                Action::Select(Select::Down | Select::Next) => {
                    self.agent = (self.agent + 1).min(agents.rows.len() - 1)
                }
                Action::Select(_) => {}
                Action::Submit => {
                    let anchor = selected;
                    return Some(Effect::Show(match &agents.rows[self.agent].id {
                        None => Pane::Chat(anchor),
                        Some(id) => Pane::Worker(anchor, id.clone()),
                    }));
                }
                _ => return self.on_tree_action(action, data, selected),
            }
            return None;
        }
        if matches!(action, Action::Select(Select::Down))
            && agents.is_some()
            && step(session, &selected, Select::Down) == selected
        {
            self.focus = Focus::Agents;
            self.agent = 0;
            return None;
        }
        self.on_tree_action(action, data, selected)
    }

    fn on_tree_action(
        &mut self,
        action: Action,
        data: &AppData,
        selected: CheckpointId,
    ) -> Option<Effect> {
        if let Some(scroll) = action.view_scroll() {
            self.scroll.process(scroll);
            return None;
        }
        let session = &data.session;
        match action {
            Action::Select(select) => {
                self.selected = Some(step(session, &selected, select));
                None
            }
            Action::Submit if selected == session.cursor => {
                Some(Effect::Show(Pane::Chat(selected)))
            }
            Action::Submit => Some(Effect::MoveCursor(selected)),
            Action::Edit(Edit::Type('c')) if selected == session.cursor => {
                Some(Effect::OpenNewCheckpoint)
            }
            Action::Edit(Edit::Type('t')) => Some(Effect::Show(Pane::Timeline(selected))),
            _ => None,
        }
    }

    pub fn render(&mut self, frame: &mut Frame, area: Rect, data: &AppData, _focused: bool) {
        let session = &data.session;
        let selected = self.sync(session);
        let checkpoint = &session.tree[&selected];
        let is_cursor = selected == session.cursor;

        let agents = AgentTree::of(data, &selected);
        self.sync_agents(agents.as_ref());
        let on_agents = self.focus == Focus::Agents;

        let keys = render_keys(if on_agents {
            "Open agent chat"
        } else if is_cursor {
            "Chat"
        } else {
            "Go to selected"
        });
        let agents = agents
            .map(|tree| {
                let rows = render_agent_tree(
                    &tree,
                    &data.streaming,
                    on_agents.then_some(self.agent),
                    SIDE_INNER,
                    SELECTED_BG,
                );
                bordered_lines(
                    Text::from(rows),
                    SIDE_WIDTH as usize,
                    Some(vec!["Agents".bold(), format!(" · {}", tree.label).gray()]),
                    Style::default().gray(),
                    Style::default(),
                )
            })
            .unwrap_or_default();
        let counts = self
            .card
            .get(session.nodes_key(&selected), || CardCounts::of(checkpoint));
        let card = render_checkpoint(
            vec![
                if is_cursor { "Active" } else { "Selected" }.bold(),
                " ".to_span(),
                selected.as_str().magenta(),
            ],
            checkpoint,
            counts,
            session.is_locked(&selected),
        );

        let wide = area.width >= SIDE_WIDTH * 2;
        let max_rows = if wide {
            (area.height as usize)
                .saturating_sub(keys.len() + agents.len() + card.len() + 2)
                .max(3)
        } else {
            usize::MAX
        };
        let mut side = keys;
        side.extend(render_tree(session, &selected, max_rows, !on_agents));
        side.extend(agents);
        side.extend(card);

        let mut lead = Vec::new();
        let area = if wide {
            let [side_area, _, main] = Layout::horizontal([
                Constraint::Length(SIDE_WIDTH),
                Constraint::Length(1),
                Constraint::Fill(1),
            ])
            .areas(area);
            frame.render_widget(Paragraph::new(side), side_area);
            main
        } else {
            lead = side;
            lead.push(Line::default());
            area
        };

        let campaign_key = CampaignKey {
            session: session.identity(),
            checkpoint: selected.clone(),
            node: checkpoint.active_campaign_node().cloned(),
            width: area.width,
            is_cursor,
        };
        let campaign = self.campaign.get(campaign_key, || {
            let note = (!is_cursor).then(|| " (selected checkpoint)".gray());
            let campaign = checkpoint.active_campaign();
            let mut lines = render_stats(campaign, area.width, note.clone());
            lines.push(Line::default());
            lines.extend(render_overview(campaign, area.width, note));
            lines
        });
        self.scroll
            .readjust(area.height, lead.len() + campaign.len());
        let rows = lead.iter().chain(campaign).skip(self.scroll.offset);
        draw_lines(frame, area, rows);
    }
}

/// One row of the checkpoint tree, in depth-first order.
struct TreeRow {
    id: CheckpointId,
    /// Box-drawing lead that places the row in the tree.
    lead: String,
}

/// The checkpoint tree in depth-first order, children oldest first.
/// An only child stays in the column of its parent, so a plain chain does not indent.
fn tree_rows(session: &Session) -> Vec<TreeRow> {
    fn push(
        session: &Session,
        id: &CheckpointId,
        prefix: &str,
        branch: &str,
        rows: &mut Vec<TreeRow>,
    ) {
        rows.push(TreeRow {
            id: id.clone(),
            lead: format!("{prefix}{branch}"),
        });
        let carry = match branch {
            "├─ " => "│  ",
            "└─ " => "   ",
            _ => "",
        };
        let prefix = format!("{prefix}{carry}");
        let children = session.children(id);
        if let [only] = children.as_slice() {
            push(session, only, &prefix, "", rows);
            return;
        }
        for (i, child) in children.iter().enumerate() {
            let branch = if i + 1 == children.len() {
                "└─ "
            } else {
                "├─ "
            };
            push(session, child, &prefix, branch, rows);
        }
    }

    let mut rows = Vec::new();
    push(session, session.root(), "", "", &mut rows);
    rows
}

/// The checkpoint that a select key moves to from `from`.
/// Up and Down walk the rows. Left goes to the parent, Right to the oldest child.
/// Next and Prev jump to the next or previous leaf.
fn step(session: &Session, from: &CheckpointId, select: Select) -> CheckpointId {
    let rows = tree_rows(session);
    let at = rows.iter().position(|row| &row.id == from).unwrap_or(0);
    let is_leaf = |row: &&TreeRow| !session.is_locked(&row.id);
    let target = match select {
        Select::Up => at.checked_sub(1).map(|i| rows[i].id.clone()),
        Select::Down => rows.get(at + 1).map(|row| row.id.clone()),
        Select::Left => session.tree[from].parent.clone(),
        Select::Right => session.children(from).first().map(|&id| id.clone()),
        Select::Next => rows[at + 1..]
            .iter()
            .find(is_leaf)
            .map(|row| row.id.clone()),
        Select::Prev => rows[..at]
            .iter()
            .rev()
            .find(is_leaf)
            .map(|row| row.id.clone()),
    };
    target.unwrap_or_else(|| from.clone())
}

fn render_keys(enter: &'static str) -> Vec<Line<'static>> {
    let keys = [
        (UP_DOWN, "Walk the tree, then agents"),
        (LEFT_RIGHT, "Parent / child"),
        ("^P/^N", "Previous / next leaf"),
        ("Enter", enter),
        ("c", "New child of active"),
        ("t", "Timeline of selected"),
    ];
    let key_width = keys.iter().map(|(key, _)| key.width()).max().unwrap_or(0);
    let lines = keys
        .iter()
        .map(|(key, action)| {
            Line::from(vec![
                format!("{key:>key_width$}").green().bold(),
                "  ".into(),
                action.to_string().into(),
            ])
        })
        .collect::<Vec<_>>();
    bordered_lines(
        Text::from(lines),
        SIDE_WIDTH as usize,
        Some(vec!["Keys".bold()]),
        Style::default().gray(),
        Style::default(),
    )
}

/// The checkpoint tree, cut to a window of `max_rows` rows around the selection.
/// The selected row shows only while `highlight` is set.
fn render_tree(
    session: &Session,
    selected: &CheckpointId,
    max_rows: usize,
    highlight: bool,
) -> Vec<Line<'static>> {
    let rows = tree_rows(session);
    let total = rows.len();
    let at = rows.iter().position(|row| &row.id == selected).unwrap_or(0);
    let start = at
        .saturating_sub(max_rows / 2)
        .min(total.saturating_sub(max_rows));
    let lines = rows
        .iter()
        .skip(start)
        .take(max_rows)
        .map(|row| tree_line(session, row, highlight && row.id == *selected))
        .collect::<Vec<_>>();

    let mut label = vec!["Checkpoints".bold()];
    if total > max_rows {
        label.push(format!(" {}/{total}", at + 1).gray());
    }
    bordered_lines(
        Text::from(lines),
        SIDE_WIDTH as usize,
        Some(label),
        Style::default().gray(),
        Style::default(),
    )
}

fn tree_line(session: &Session, row: &TreeRow, selected: bool) -> Line<'static> {
    let checkpoint = &session.tree[&row.id];
    let locked = session.is_locked(&row.id);
    let glyph = if row.id == session.cursor {
        icons::filled_circle().green().bold()
    } else if locked {
        icons::dot().dark_gray()
    } else {
        icons::circle().gray()
    };
    let mode = match checkpoint.mode {
        GameMode::Edit => "E".cyan(),
        GameMode::Play => "P".green(),
    };

    let lead = if row.lead.width() > MAX_LEAD {
        let tail = row
            .lead
            .chars()
            .rev()
            .take(MAX_LEAD - 1)
            .collect::<Vec<_>>();
        format!("…{}", tail.into_iter().rev().collect::<String>())
    } else {
        row.lead.clone()
    };
    let room = SIDE_INNER.saturating_sub(lead.width() + 4);
    let label = match checkpoint.stamp() {
        Some(stamp) => fit(stamp, room).magenta(),
        None => fit("Active", room).green(),
    };

    let spans = vec![lead.dark_gray(), glyph, " ".into(), mode, " ".into(), label];
    let spans = if selected {
        spans.into_iter().map(|span| span.bg(SELECTED_BG)).collect()
    } else {
        spans
    };
    Line::from(spans)
}

fn awaiting_label(awaiting: &Awaiting) -> Span<'static> {
    match awaiting {
        Awaiting::Message => "a message".gray(),
        Awaiting::FollowUp => "a follow-up".yellow(),
        Awaiting::Choice { .. } => "a choice".cyan(),
        Awaiting::Commit { .. } => "a confirm".green(),
        Awaiting::Kickoff { .. } => "the kickoff".magenta(),
        Awaiting::Recover { .. } => "a recovery".red(),
        Awaiting::Nothing => "nothing".dark_gray(),
    }
}

fn render_stats(
    campaign: &Campaign,
    width: u16,
    note: Option<Span<'static>>,
) -> Vec<Line<'static>> {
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
        Some(
            [Some("Campaign Stats".bold()), note]
                .into_iter()
                .flatten()
                .collect(),
        ),
        Style::default().gray(),
        Style::default(),
    )
}

fn render_overview(
    campaign: &Campaign,
    width: u16,
    note: Option<Span<'static>>,
) -> Vec<Line<'static>> {
    let mut doc = Document::new();
    view::brief(campaign, &mut doc);
    view::house_rules(campaign, &mut doc);
    view::metadata(campaign, &mut doc);
    let md = doc.render_markdown(0);
    let text = markdown::render(&md, bordered_inner(width.into()));
    bordered_lines(
        text,
        width as usize,
        Some(
            [Some("Campaign Overview".bold()), note]
                .into_iter()
                .flatten()
                .collect(),
        ),
        Style::default().gray(),
        Style::default(),
    )
}

fn count_line(count: usize, singular: &str, plural: &str, color: Color) -> Line<'static> {
    Line::from(vec![
        if count == 0 {
            "No".gray()
        } else {
            count.to_string().fg(color).bold()
        },
        format!(" {}", if count == 1 { singular } else { plural }).gray(),
    ])
}

/// The counts on a checkpoint card. Each count walks all rounds of the checkpoint.
#[derive(PartialEq)]
struct CardCounts {
    edits: usize,
    exchanges: usize,
    commands: usize,
    workers: usize,
}

impl CardCounts {
    fn of(checkpoint: &Checkpoint) -> Self {
        let exchanges = checkpoint
            .chat(None)
            .iter()
            .filter(|msg| match msg {
                Message::User { content } => content
                    .iter()
                    .any(|c| matches!(c, UserContent::Text { .. })),
                _ => false,
            })
            .count();
        Self {
            edits: checkpoint
                .rounds()
                .filter(|round| round.campaign.is_some())
                .count(),
            exchanges,
            commands: checkpoint.commands().len(),
            workers: checkpoint.workers().len(),
        }
    }
}

fn render_checkpoint(
    label: Vec<Span<'_>>,
    checkpoint: &Checkpoint,
    counts: &CardCounts,
    locked: bool,
) -> Vec<Line<'static>> {
    let mut lines = Vec::new();

    lines.push(Line::from(age(checkpoint.created_at).gray()));

    if let Some(stamp) = checkpoint.stamp() {
        lines.push(Line::from(vec![
            "Stamp: ".gray(),
            stamp.to_string().magenta(),
        ]));
    }

    lines.push(Line::from(vec![
        "Mode: ".gray(),
        match &checkpoint.mode {
            GameMode::Edit => "Editing Campaign".cyan(),
            GameMode::Play => "In Play".green(),
        },
    ]));

    lines.push(if locked {
        Line::from(vec!["Locked: ".gray(), "branch to continue".yellow()])
    } else {
        Line::from(vec![
            "Awaits: ".gray(),
            awaiting_label(checkpoint.awaiting()),
        ])
    });

    lines.push(if counts.edits == 0 {
        Line::from("No campaign edits".green())
    } else {
        count_line(
            counts.edits,
            "campaign edit",
            "campaign edits",
            Color::Green,
        )
    });

    lines.push(count_line(
        counts.exchanges,
        "chat exchange",
        "chat exchanges",
        Color::Blue,
    ));
    lines.push(count_line(
        counts.commands,
        "command invoked",
        "commands invoked",
        Color::Yellow,
    ));
    lines.push(count_line(
        counts.workers,
        "worker executed",
        "workers executed",
        Color::Magenta,
    ));

    bordered_lines(
        Text::from(lines),
        SIDE_WIDTH as usize,
        Some(label),
        Style::default().gray(),
        Style::default(),
    )
}

#[cfg(test)]
mod tests {
    use myte_core::campaign::Campaign;
    use myte_dm::session::GameMode;

    use super::*;
    use crate::components::transcript::tests::round;
    use crate::session::Round;
    use crate::testing::{app_data, draw, text};

    /// Draw the hub, then a fresh hub with no cache, and compare the two.
    fn check(hub: &mut Hub, data: &mut AppData, width: u16) -> String {
        crate::testing::age(&mut data.session);
        let cached = draw(width, 40, |frame| {
            hub.render(frame, frame.area(), data, true)
        });
        let fresh = draw(width, 40, |frame| {
            Hub::default().render(frame, frame.area(), data, true)
        });
        assert_eq!(text(&cached), text(&fresh));
        assert_eq!(cached, fresh);
        text(&cached)
    }

    fn edit(title: &str) -> Round {
        let mut campaign = Campaign::default();
        campaign.brief.title = Some(title.into());
        Round {
            campaign: Some(Box::new(campaign)),
            ..round(0, None)
        }
    }

    #[test]
    fn the_cached_hub_matches_a_fresh_hub_through_session_changes() {
        let mut session = Session::default();
        session.append_round(round(0, None));
        let mut data = app_data(session);
        let mut hub = Hub::default();
        for width in [120, 60, 120] {
            check(&mut hub, &mut data, width);
        }

        data.session.append_round(edit("The Gate Keep"));
        assert!(check(&mut hub, &mut data, 120).contains("The Gate Keep"));
        data.session.append_round(round(1, None));
        assert!(check(&mut hub, &mut data, 120).contains("The Gate Keep"));

        data.session.undo();
        data.session.undo();
        assert!(!check(&mut hub, &mut data, 120).contains("The Gate Keep"));
        data.session.redo();
        assert!(check(&mut hub, &mut data, 120).contains("The Gate Keep"));

        let root = data.session.cursor.clone();
        data.session
            .create_checkpoint(GameMode::Play, "At the gate".to_string(), None, false);
        data.session.append_round(edit("The Mill"));
        assert!(check(&mut hub, &mut data, 120).contains("The Mill"));
        data.session.move_cursor(&root);
        assert!(check(&mut hub, &mut data, 120).contains("The Gate Keep"));

        let mut other = Session::default();
        other.append_round(edit("Elsewhere"));
        data.session = other;
        assert!(check(&mut hub, &mut data, 120).contains("Elsewhere"));
    }
}
