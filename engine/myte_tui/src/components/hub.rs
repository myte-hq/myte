use std::collections::HashMap;

use myte_core::campaign::Campaign;
use myte_core::document::Document;
use myte_core::entry::{Categorize, Category};
use myte_core::icons;
use myte_core::lore::LoreKind;
use myte_core::rule::HouseRule;
use myte_core::view::{self, Stats};
use myte_dm::message::{Message, UserContent};
use myte_dm::session::{Awaiting, GameMode};
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Style, Stylize};
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::Paragraph;
use unicode_width::UnicodeWidthStr;

use crate::action::{Action, Edit, Select};
use crate::memo::Memo;
use crate::pane::Pane;
use crate::pane::status::JUMP_KEY;
use crate::session::{Checkpoint, CheckpointId, NodeId, NodesKey, SessionIdentity};
use crate::state::{AppData, Effect, ScrollState};
use crate::ui::wrap::{bordered_inner, bordered_lines};
use crate::ui::{LEFT_RIGHT, MID_DOT, PROSE_WIDTH, age, column, draw_lines, fit, markdown};

/// Width of the side column: the key panel and the checkpoint cards, borders included.
const SIDE_WIDTH: u16 = 40;

/// Content width inside a bordered side panel.
const SIDE_INNER: usize = SIDE_WIDTH as usize - 4;

/// The children with a number key. The others wait for a tree view.
const CHILD_KEYS: usize = 9;

/// The hub of one checkpoint: cards for its parent, itself and its children, and its campaign.
///
/// The checkpoint is the anchor of [`Pane::Hub`]. The keys go to the hub of the parent or
/// of a child, in place of this one. They view a checkpoint and never move the cursor.
///
/// The campaign panels and the card counts are cached. Their keys hold every input:
/// see [`CampaignKey`] and [`NodesKey`]. The keys and the card text with its age build
/// at each draw. Debug builds check the cache, see [`Memo::get`].
pub struct Hub {
    scroll: ScrollState,
    /// The checkpoint of the last draw. Another checkpoint starts at the top.
    shown: Option<CheckpointId>,
    /// The campaign stats and overview panels. The overview renders markdown.
    campaign: Memo<CampaignKey, Vec<Line<'static>>>,
    cards: HashMap<CheckpointId, Memo<NodesKey, CardCounts>>,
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
}

impl Default for Hub {
    fn default() -> Self {
        Self {
            scroll: ScrollState::pager(),
            shown: None,
            campaign: Memo::default(),
            cards: HashMap::new(),
        }
    }
}

impl Hub {
    pub fn on_action(
        &mut self,
        action: Action,
        data: &AppData,
        anchor: &CheckpointId,
    ) -> Option<Effect> {
        if let Some(scroll) = action.pager_scroll() {
            self.scroll.process(scroll);
            return None;
        }
        let session = &data.session;
        let view = |id: &CheckpointId| Some(Effect::Replace(Pane::Hub(id.clone())));
        match action {
            Action::Select(Select::Left) => view(session.tree.get(anchor)?.parent.as_ref()?),
            Action::Select(Select::Right) => view(session.children(anchor).first()?),
            Action::Edit(Edit::Type(key @ '1'..='9')) => {
                let at = key as usize - '1' as usize;
                view(session.children(anchor).get(at)?)
            }
            Action::Submit => Some(Effect::Show(Pane::Chat(anchor.clone()))),
            Action::Edit(Edit::Type('c')) => Some(Effect::OpenCreateBranch),
            Action::Delete => Some(Effect::AskDeleteCheckpoint(anchor.clone())),
            Action::Edit(Edit::Type('a')) => Some(Effect::Show(Pane::Agents(anchor.clone()))),
            Action::Edit(Edit::Type('s')) => Some(Effect::StartSnake),
            _ => None,
        }
    }

    pub fn render(&mut self, frame: &mut Frame, area: Rect, data: &AppData, anchor: &CheckpointId) {
        let session = &data.session;
        let Some(checkpoint) = session.tree.get(anchor) else {
            return;
        };
        if self.shown.as_ref() != Some(anchor) {
            self.shown = Some(anchor.clone());
            self.scroll = ScrollState::pager();
        }

        let mut side = render_keys(session.is_locked(anchor), checkpoint.parent.is_none());
        side.extend(self.render_cards(data, anchor));

        let mut lead = Vec::new();
        let area = if area.width >= SIDE_WIDTH * 2 {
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
        let area = column(area, PROSE_WIDTH);

        let campaign_key = CampaignKey {
            session: session.identity(),
            checkpoint: anchor.clone(),
            node: checkpoint.active_campaign_node().cloned(),
            width: area.width,
        };
        let campaign = self.campaign.get(campaign_key, || {
            let campaign = checkpoint.active_campaign();
            let mut lines = render_stats(campaign, area.width);
            lines.push(Line::default());
            lines.extend(render_overview(campaign, area.width));
            lines
        });
        self.scroll
            .readjust(area.height, lead.len() + campaign.len());
        let rows = lead.iter().chain(campaign).skip(self.scroll.offset);
        draw_lines(frame, area, rows);
    }

    /// The parent, the viewed checkpoint and its children, one card each, top to bottom.
    /// A line names the cursor when no card shows it.
    fn render_cards(&mut self, data: &AppData, anchor: &CheckpointId) -> Vec<Line<'static>> {
        let session = &data.session;
        let parent = session.tree[anchor].parent.clone();
        let children = session.children(anchor);

        let mut cards: Vec<(Vec<Span<'static>>, &CheckpointId)> = Vec::new();
        if let Some(parent) = &parent {
            cards.push((vec!["Parent".into()], parent));
        }
        cards.push((vec!["Viewing".into()], anchor));
        for (i, child) in children.iter().take(CHILD_KEYS).enumerate() {
            cards.push((vec![format!("Child {}", i + 1).into()], child));
        }

        let mut lines = Vec::new();
        for (relation, id) in &cards {
            let counts = self
                .cards
                .entry((*id).clone())
                .or_default()
                .get(session.nodes_key(id), || CardCounts::of(&session.tree[*id]));
            lines.extend(render_card(
                data,
                id,
                relation.clone(),
                counts,
                *id == anchor,
            ));
        }
        if children.len() > CHILD_KEYS {
            let more = children.len() - CHILD_KEYS;
            lines.push(Line::from(
                format!(" +{more} more children").dark_gray().italic(),
            ));
        }
        if !cards.iter().any(|(_, id)| **id == session.cursor) {
            lines.push(cursor_line(data));
        }
        lines
    }
}

/// The Del key shows only on a checkpoint with no children. On the root, it deletes the session.
fn render_keys(locked: bool, root: bool) -> Vec<Line<'static>> {
    let enter = match locked {
        true => "View the locked Main Chat",
        false => "Play in the Main Chat",
    };
    let mut main = vec![
        ("Enter", enter),
        ("Tab", "Timeline of agent actions"),
        ("a", "List of agent runs"),
        ("c", "Create Branch"),
    ];
    match (locked, root) {
        (true, _) => {}
        (false, true) => main.push(("Del", "Delete the session")),
        (false, false) => main.push(("Del", "Delete this checkpoint")),
    }
    let groups: [(Option<&str>, &[(&str, &str)]); 2] = [
        (None, &main),
        (
            Some("Switch checkpoints"),
            &[
                (LEFT_RIGHT, "Parent / first child"),
                ("1-9", "Child by number"),
            ],
        ),
    ];
    let key_width = groups
        .iter()
        .flat_map(|(_, keys)| keys.iter())
        .map(|(key, _)| key.width())
        .max()
        .unwrap_or(0);
    let mut lines = Vec::new();
    for (header, keys) in groups {
        if let Some(header) = header {
            lines.push(Line::default());
            lines.push(Line::from(header.to_string().gray().italic()));
        }
        lines.extend(keys.iter().map(|(key, action)| {
            Line::from(vec![
                format!("{key:>key_width$}").green().bold(),
                "  ".into(),
                action.to_string().into(),
            ])
        }));
    }
    bordered_lines(
        Text::from(lines),
        SIDE_WIDTH as usize,
        Some(vec!["Keys".bold()]),
        Style::default().gray(),
        Style::default(),
    )
}

/// The glyph of the cursor checkpoint: a running mark while its round streams.
fn cursor_glyph(data: &AppData) -> Span<'static> {
    match data.streaming.is_streaming() {
        true => icons::running().green().bold(),
        false => icons::filled_circle().green().bold(),
    }
}

/// A card: the relation and the ID in the title, then the stats.
/// The cursor has a green title. The viewed checkpoint has a bright border and the
/// full stats, see [`card_details`]. The others have two lines, see [`card_summary`].
fn render_card(
    data: &AppData,
    id: &CheckpointId,
    relation: Vec<Span<'static>>,
    counts: &CardCounts,
    viewed: bool,
) -> Vec<Line<'static>> {
    let session = &data.session;
    let checkpoint = &session.tree[id];
    let is_cursor = *id == session.cursor;

    let mut title: Vec<Span<'static>> = relation
        .into_iter()
        .map(|span| match is_cursor {
            true => span.green().bold(),
            false => span.bold(),
        })
        .collect();
    title.push(" ".into());
    title.push(id.as_str().to_string().magenta());
    if is_cursor {
        title.push(" ".into());
        title.push(cursor_glyph(data));
    }

    let (body, border) = match viewed {
        true => (
            card_details(checkpoint, counts, session.is_locked(id)),
            Style::default(),
        ),
        false => (
            card_summary(checkpoint, counts),
            Style::default().dark_gray(),
        ),
    };
    bordered_lines(
        Text::from(body),
        SIDE_WIDTH as usize,
        Some(title),
        border,
        Style::default(),
    )
}

/// Two lines: the mode with the stamp or the awaited input, then the age and the counts
/// that are not zero.
fn card_summary(checkpoint: &Checkpoint, counts: &CardCounts) -> Vec<Line<'static>> {
    let mode = match checkpoint.mode {
        GameMode::Edit => "Edit".cyan(),
        GameMode::Play => "Play".green(),
        GameMode::Debug => "Debug".red(),
    };
    let state = match checkpoint.stamp() {
        Some(stamp) => vec![stamp.to_string().magenta()],
        None => vec!["Awaits ".gray(), awaiting_label(checkpoint.awaiting())],
    };
    let first = [vec![mode, MID_DOT.dark_gray()], state].concat();

    let mut second = vec![age(checkpoint.created_at).gray()];
    for (count, singular, plural, color) in [
        (counts.edits, "edit", "edits", Color::Green),
        (counts.exchanges, "chat", "chats", Color::Blue),
        (counts.commands, "cmd", "cmds", Color::Yellow),
        (counts.workers, "worker", "workers", Color::Magenta),
    ] {
        if count == 0 {
            continue;
        }
        second.push(MID_DOT.dark_gray());
        second.push(count.to_string().fg(color).bold());
        second.push(format!(" {}", if count == 1 { singular } else { plural }).gray());
    }
    vec![clip(first, SIDE_INNER), clip(second, SIDE_INNER)]
}

/// One line each: the age, the stamp, the mode, the lock or the awaited input, and every count.
fn card_details(checkpoint: &Checkpoint, counts: &CardCounts, locked: bool) -> Vec<Line<'static>> {
    let mut lines = vec![vec![age(checkpoint.created_at).gray()]];

    if let Some(stamp) = checkpoint.stamp() {
        lines.push(vec!["Stamp: ".gray(), stamp.to_string().magenta()]);
    }

    lines.push(vec![
        "Mode: ".gray(),
        match checkpoint.mode {
            GameMode::Edit => "Editing Campaign".cyan(),
            GameMode::Play => "In Play".green(),
            GameMode::Debug => "In Surgery".red(),
        },
    ]);

    lines.push(match (locked, checkpoint.awaiting()) {
        (true, _) => vec!["Locked: ".gray(), "branch to continue".yellow()],
        (false, Awaiting::Nothing) => vec!["Closed: ".gray(), "undo to play on".yellow()],
        (false, awaiting) => vec!["Awaits: ".gray(), awaiting_label(awaiting)],
    });

    lines.push(match counts.edits {
        0 => vec!["No campaign edits".green()],
        n => count_spans(n, "campaign edit", "campaign edits", Color::Green),
    });
    lines.push(count_spans(
        counts.exchanges,
        "chat exchange",
        "chat exchanges",
        Color::Blue,
    ));
    lines.push(count_spans(
        counts.commands,
        "command invoked",
        "commands invoked",
        Color::Yellow,
    ));
    lines.push(count_spans(
        counts.workers,
        "worker executed",
        "workers executed",
        Color::Magenta,
    ));

    lines
        .into_iter()
        .map(|spans| clip(spans, SIDE_INNER))
        .collect()
}

fn count_spans(count: usize, singular: &str, plural: &str, color: Color) -> Vec<Span<'static>> {
    vec![
        match count {
            0 => "No".gray(),
            n => n.to_string().fg(color).bold(),
        },
        format!(" {}", if count == 1 { singular } else { plural }).gray(),
    ]
}

/// Names the cursor checkpoint and the key that goes there.
fn cursor_line(data: &AppData) -> Line<'static> {
    let session = &data.session;
    let (id, checkpoint) = session.active_checkpoint();
    let mut spans = vec![
        " ".into(),
        cursor_glyph(data),
        " Active ".green().bold(),
        id.as_str().to_string().magenta(),
    ];
    if let Some(stamp) = checkpoint.stamp() {
        spans.push(MID_DOT.dark_gray());
        spans.push(stamp.to_string().gray());
    }
    spans.push(MID_DOT.dark_gray());
    spans.push(JUMP_KEY.green());
    clip(spans, SIDE_WIDTH as usize)
}

/// Cut `spans` to `width` columns. The last span that fits only in part ends with an ellipsis.
fn clip(spans: Vec<Span<'static>>, width: usize) -> Line<'static> {
    let mut out = Vec::new();
    let mut used = 0;
    for span in spans {
        let span_width = span.content.width();
        if used + span_width <= width {
            used += span_width;
            out.push(span);
            continue;
        }
        let room = width - used;
        if room > 0 {
            out.push(Span::styled(fit(&span.content, room), span.style));
        }
        break;
    }
    Line::from(out)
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

/// One count in the campaign stats: the number in its own color, then the name.
struct Tally {
    count: usize,
    singular: &'static str,
    plural: &'static str,
    color: Color,
}

impl Tally {
    const fn new(count: usize, singular: &'static str, plural: &'static str, color: Color) -> Self {
        Self {
            count,
            singular,
            plural,
            color,
        }
    }

    const fn category(category: Category, count: usize, color: Color) -> Self {
        Self::new(count, category.singular(), category.plural(), color)
    }

    const fn lore(kind: LoreKind, count: usize) -> Self {
        Self::category(kind.category(), count, lore_color(kind))
    }

    fn spans(&self) -> [Span<'static>; 2] {
        let name = match self.count {
            1 => self.singular,
            _ => self.plural,
        };
        [
            match self.count {
                0 => "0".gray(),
                n => n.to_string().fg(self.color).bold(),
            },
            format!(" {name}").gray(),
        ]
    }
}

/// The color of the counts of a lore kind.
const fn lore_color(kind: LoreKind) -> Color {
    match kind {
        LoreKind::Region => Color::Blue,
        LoreKind::Location => Color::Green,
        LoreKind::Character => Color::Magenta,
        LoreKind::Item => Color::Yellow,
    }
}

/// The campaign stats, one section per line: the campaign, the lorebook and the world graph.
/// The section names line up in a column.
///
/// The pattern names every field of [`Stats`], so a new count does not compile until it
/// has a section here.
fn render_stats(campaign: &Campaign, width: u16) -> Vec<Line<'static>> {
    let Stats {
        lore,
        house_rules,
        location_links,
        locations_in_regions,
        placed_characters,
        placed_items,
    } = Stats::of(campaign);

    let sections: [(&str, Vec<Tally>); 3] = [
        (
            "Campaign",
            vec![Tally::category(
                HouseRule::CATEGORY,
                house_rules,
                Color::Cyan,
            )],
        ),
        (
            "Lorebook",
            lore.into_iter()
                .map(|(kind, count)| Tally::lore(kind, count))
                .collect(),
        ),
        (
            "World Graph",
            vec![
                Tally::new(
                    location_links,
                    "location link",
                    "location links",
                    lore_color(LoreKind::Location),
                ),
                Tally::new(
                    locations_in_regions,
                    "location in a region",
                    "locations in regions",
                    lore_color(LoreKind::Region),
                ),
                Tally::new(
                    placed_characters,
                    "placed character",
                    "placed characters",
                    lore_color(LoreKind::Character),
                ),
                Tally::new(
                    placed_items,
                    "placed item",
                    "placed items",
                    lore_color(LoreKind::Item),
                ),
            ],
        ),
    ];

    let name_width = (sections.iter())
        .map(|(name, _)| name.width())
        .max()
        .unwrap_or(0);
    let lines = sections
        .into_iter()
        .map(|(name, tallies)| {
            let mut spans = vec![format!("{name:<name_width$}  ").bold()];
            for (i, tally) in tallies.iter().enumerate() {
                if i > 0 {
                    spans.push(MID_DOT.dark_gray());
                }
                spans.extend(tally.spans());
            }
            Line::from(spans)
        })
        .collect::<Vec<_>>();

    bordered_lines(
        Text::from(lines),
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
    view::metadata(campaign, &mut doc);
    let md = doc.render_markdown(0);
    let text = markdown::render(&md, bordered_inner(width.into()));
    bordered_lines(
        text,
        width as usize,
        Some(vec!["Campaign Overview".bold()]),
        Style::default().gray(),
        Style::default(),
    )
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

#[cfg(test)]
mod tests {
    use myte_core::campaign::Campaign;
    use myte_dm::session::{Author, GameMode};

    use super::*;
    use crate::components::transcript::tests::round;
    use crate::session::{Round, Session};
    use crate::testing::{app_data, draw, lorebook, text};

    /// Draw the hub, then a fresh hub with no cache, and compare the two.
    fn check(hub: &mut Hub, data: &mut AppData, anchor: &CheckpointId, width: u16) -> String {
        crate::testing::age(&mut data.session);
        let cached = draw(width, 40, |frame| {
            hub.render(frame, frame.area(), data, anchor)
        });
        let fresh = draw(width, 40, |frame| {
            Hub::default().render(frame, frame.area(), data, anchor)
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

    fn branch(data: &mut AppData, stamp: &str) -> CheckpointId {
        data.session
            .create_checkpoint(GameMode::Play, stamp.to_string(), None, Author::User);
        data.session.cursor.clone()
    }

    fn viewed(effect: Option<Effect>) -> Option<CheckpointId> {
        match effect? {
            Effect::Replace(Pane::Hub(id)) => Some(id),
            _ => None,
        }
    }

    #[test]
    fn the_cached_hub_matches_a_fresh_hub_through_session_changes() {
        let mut session = Session::default();
        session.append_round(round(0, None));
        let mut data = app_data(session);
        let root = data.session.cursor.clone();
        let mut hub = Hub::default();
        for width in [120, 60, 120] {
            check(&mut hub, &mut data, &root, width);
        }

        data.session.append_round(edit("The Gate Keep"));
        assert!(check(&mut hub, &mut data, &root, 120).contains("The Gate Keep"));
        data.session.append_round(round(1, None));
        assert!(check(&mut hub, &mut data, &root, 120).contains("The Gate Keep"));

        data.session.undo(&mut String::new());
        data.session.undo(&mut String::new());
        assert!(!check(&mut hub, &mut data, &root, 120).contains("The Gate Keep"));
        data.session.redo(&mut String::new());
        assert!(check(&mut hub, &mut data, &root, 120).contains("The Gate Keep"));

        let child = branch(&mut data, "At the gate");
        data.session.append_round(edit("The Mill"));
        assert!(!check(&mut hub, &mut data, &root, 120).contains("The Mill"));
        assert!(check(&mut hub, &mut data, &child, 120).contains("The Mill"));
        data.session.move_cursor(&root);
        assert!(check(&mut hub, &mut data, &child, 120).contains("The Mill"));
        assert!(check(&mut hub, &mut data, &root, 120).contains("The Gate Keep"));

        let mut other = Session::default();
        other.append_round(edit("Elsewhere"));
        let other_root = other.cursor.clone();
        data.session = other;
        assert!(check(&mut hub, &mut data, &other_root, 120).contains("Elsewhere"));
    }

    #[test]
    fn the_stats_show_the_campaign_the_lorebook_and_the_world_graph() {
        let (campaign, _, _) = lorebook();
        let mut data = app_data(Session::new(Box::new(campaign)));
        let root = data.session.cursor.clone();

        let screen = check(&mut Hub::default(), &mut data, &root, 200);
        for section in [
            "Campaign     0 house rules",
            "Lorebook     0 regions \u{b7} 0 locations \u{b7} 1 character \u{b7} 1 item",
            "World Graph  0 location links \u{b7} 0 locations in regions \u{b7} 0 placed characters",
        ] {
            assert!(screen.contains(section), "{section}: {screen}");
        }
    }

    #[test]
    fn the_keys_view_the_parent_and_the_children() {
        let mut data = app_data(Session::default());
        let root = data.session.cursor.clone();
        let first = branch(&mut data, "Fork");
        data.session.move_cursor(&root);
        let second = branch(&mut data, "Fork");
        let mut hub = Hub::default();
        let mut press = |action, anchor: &CheckpointId| hub.on_action(action, &data, anchor);

        let left = || Action::Select(Select::Left);
        let key = |key| Action::Edit(Edit::Type(key));
        assert_eq!(viewed(press(left(), &first)), Some(root.clone()));
        assert_eq!(viewed(press(left(), &root)), None);
        assert_eq!(
            viewed(press(Action::Select(Select::Right), &root)),
            Some(first)
        );
        assert_eq!(viewed(press(key('2'), &root)), Some(second.clone()));
        assert_eq!(viewed(press(key('3'), &root)), None);
        assert!(matches!(
            press(Action::Submit, &root),
            Some(Effect::Show(Pane::Chat(id))) if id == root
        ));
        assert!(matches!(
            press(key('c'), &root),
            Some(Effect::OpenCreateBranch)
        ));
        assert!(matches!(
            press(key('a'), &root),
            Some(Effect::Show(Pane::Agents(id))) if id == root
        ));
        assert_eq!(
            data.session.cursor, second,
            "viewing never moves the cursor"
        );
    }

    #[test]
    fn the_cards_show_the_relations_and_name_the_cursor_elsewhere() {
        let mut data = app_data(Session::default());
        let root = data.session.cursor.clone();
        let middle = branch(&mut data, "At the gate");
        let leaf = branch(&mut data, "In the keep");
        let mut hub = Hub::default();

        let screen = check(&mut hub, &mut data, &middle, 120);
        for label in [
            format!("─ Parent {root}"),
            format!("─ Viewing {middle}"),
            format!("─ Child 1 {leaf}"),
            "At the gate".to_string(),
            "In the keep".to_string(),
        ] {
            assert!(screen.contains(&label), "{label}: {screen}");
        }
        assert!(!screen.contains("Active"), "{screen}");

        let screen = check(&mut hub, &mut data, &root, 120);
        assert!(!screen.contains("─ Parent"), "{screen}");
        assert!(screen.contains(&format!("Active {leaf}")), "{screen}");
    }
}
