//! The transcript of a chat pane, with a render cache.
//!
//! The view pulls its inputs at render time and compares cheap keys:
//!
//! - Committed rounds never change, so their lines are cached by node ID and [`ViewKey`].
//!   The cache keeps the rounds of all checkpoints, so undo, redo and checkpoint moves
//!   reuse them.
//! - The live round changes in place. When the streaming revision moves, each item of
//!   the live round gets a fingerprint, and only the items with a new fingerprint render.
//!   When a round commits, its items take their lines from the live round by fingerprint.
//!
//! A draw touches only the visible lines: no line is cloned, no paragraph is built.
//!
//! Find draws the same rows below the agent context, see [`crate::components::find`].
//! The slot of a round is the index of its round node in the checkpoint. The round in
//! flight comes last.
//!
//! # Rules
//!
//! A broken rule shows as stale lines on screen, with no error. Debug builds check
//! the cache against fresh renders, see [`TranscriptView::audit`].
//!
//! | Rule | Kept by |
//! |---|---|
//! | A node never changes after it is made, and keeps its ID through undo and redo | Private fields of `Node` and `Checkpoint` (compiler) |
//! | A replaced session clears the cache | [`SessionIdentity`], new for each session value (compiler) |
//! | [`ViewKey`] holds every setting that changes the lines | [`Item::lines`] gets only a `ViewKey` (compiler) |
//! | [`Item::fingerprint`] hashes every field that [`Item::lines`] reads | Hand-kept. Change both together. |
//! | Each change to the live messages increases [`Streaming::revision`] | Hand-kept, in `Streaming` |
//!
//! [`Streaming::revision`]: crate::state::streaming::Streaming::revision

use myte_core::icons;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

use myte_dm::message::{
    AssistantContent, Message, Reasoning, ToolCall, ToolResult, ToolResultContent, UserContent,
};
use myte_dm::persona::masters::DUNGEON_MASTER;
use myte_dm::session::{GameMode, split_note};
use myte_dm::tools::{WorkerId, find_cmd_stamp};
use ratatui::prelude::*;
use ratatui::text::ToSpan;

use crate::action::Scroll;
use crate::session::{Checkpoint, CheckpointId, NodeId, Round, SessionIdentity};
use crate::state::{AppData, ScrollState};
use crate::ui::json::json_text;
use crate::ui::wrap::{bordered_inner, bordered_lines, box_inner, box_lines};
use crate::ui::{COLUMN_WIDTH, MID_DOT, column, draw_lines, markdown};

pub const TOOL_BORDER: Style = Style::new().fg(Color::Gray);
pub const TOOL_CONTENT: Style = Style::new().fg(Color::DarkGray);

/// The rows of an engine note that stay visible while tool calls are folded.
const FOLDED_NOTE_LINES: usize = 5;

/// How often a debug build checks the live round, in syncs. See [`TranscriptView::audit`].
#[cfg(debug_assertions)]
const LIVE_AUDIT_EVERY: usize = 4;

/// The separator row between two items.
static BLANK: Line<'static> = Line {
    style: Style::new(),
    alignment: None,
    spans: Vec::new(),
};

type Lines = Arc<[Line<'static>]>;

/// The addressable blocks of one round of one chat. Rows are relative to the first row of
/// the round: add [`TranscriptView::start_of`] for the row in the view.
///
/// A round with no lines has no chapters, and no map.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ChapterMap {
    /// The first row of the first block.
    pub first: usize,
    /// The first row of the last block.
    pub last: usize,
    /// The first row of each tool call block, by `internal_call_id`.
    pub by_call: HashMap<String, usize>,
    /// The first row of each tool call block with a result that has the stamp of the
    /// command, by `cmd_id`. See [`myte_dm::tools::cmd_stamp`].
    pub by_cmd: HashMap<String, usize>,
}

/// The lines of one committed round, with the chapters in them.
#[derive(Clone)]
struct Rendered {
    lines: Lines,
    chapters: Arc<ChapterMap>,
}

/// Lines of items, by fingerprint, for reuse by the next render.
type Spare = HashMap<u64, Vec<Line<'static>>>;

/// Everything outside the messages that changes how a transcript renders.
/// [`Item::lines`] gets only this key, so a new setting must enter it to reach the renderer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct ViewKey {
    width: u16,
    show_tool_calls: bool,
    show_reasoning: bool,
    reveal: Option<Reveal>,
    /// The public channel of play mode: a round of the Dungeon Master in the slim view shows
    /// only its text, with no tool call and no thinking rows.
    public: bool,
}

impl ViewKey {
    fn new(data: &AppData, width: u16, reveal: Option<Reveal>) -> Self {
        Self {
            width,
            show_tool_calls: data.detail.tool_calls(),
            show_reasoning: data.detail.reasoning(),
            reveal,
            public: false,
        }
    }

    /// The key for a round of `persona` on a checkpoint in `mode`, see [`ViewKey::public`].
    fn of_round(self, mode: &GameMode, persona: Option<&str>, target: Option<&WorkerId>) -> Self {
        let public = !self.show_tool_calls
            && matches!(mode, GameMode::Play)
            && target.is_none()
            && persona == Some(DUNGEON_MASTER);
        Self { public, ..self }
    }

    /// The key for the round in `slot`. A reveal changes the lines of its own round only,
    /// so the other rounds keep their cached lines when a reveal starts or ends.
    fn at(self, slot: usize) -> Self {
        Self {
            reveal: self.reveal.filter(|reveal| reveal.slot == slot),
            ..self
        }
    }

    /// The key with no reveal. Lines of items with the same fingerprint and the same plain
    /// key are the same, because the fingerprint holds the reveal of its item.
    fn plain(self) -> Self {
        Self {
            reveal: None,
            ..self
        }
    }
}

/// One tool call block of a round that shows its arguments and result at any detail level.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct Reveal {
    slot: usize,
    /// The hash of the `cmd_id` of the command, see [`cmd_hash`].
    cmd: u64,
}

fn cmd_hash(cmd_id: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    cmd_id.hash(&mut hasher);
    hasher.finish()
}

/// Where a chat opens. A `slot` is the index of a round among the round nodes of the
/// checkpoint, see [`TranscriptView::start_of`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChapterTarget {
    /// The top of the chat.
    Top,
    /// The first block of the round.
    First(usize),
    /// The last block of the round.
    Last(usize),
    /// The tool call block of a command, with its arguments and result unfolded.
    /// A round with no stamp for the command opens at its first block.
    Command { slot: usize, cmd_id: String },
}

/// The transcript of one agent, master or worker, on one checkpoint: the anchor.
/// The round in flight shows only when the anchor is the session cursor.
pub struct TranscriptView {
    /// The worker to show. `None` shows the master agent.
    target: Option<WorkerId>,
    scroll: ScrollState,
    /// The session that `rounds` belongs to. `None` before the first sync.
    session: Option<SessionIdentity>,
    /// The checkpoint that `layout` shows. `None` before the first sync.
    anchor: Option<CheckpointId>,
    /// The lines and chapters of each committed round, joined with separators.
    rounds: HashMap<(NodeId, ViewKey), Rendered>,
    layout: Layout,
    live: Live,
    /// Increases each time that the layout changes.
    layout_version: u64,
    /// The chapter of the last hop, see [`TranscriptView::step_chapter`].
    hop: Option<Hop>,
    /// The block that shows in full. Ends when the pane closes, see [`Self::clear_reveal`].
    reveal: Option<Reveal>,
    /// A chapter to scroll to at the next render, after the sync.
    pending: Option<ChapterTarget>,
    /// Counts the audits, see [`TranscriptView::audit`].
    #[cfg(debug_assertions)]
    audits: usize,
}

/// A hop to a chapter. It holds only while the layout it points into holds.
#[derive(Debug, Clone, Copy)]
struct Hop {
    row: usize,
    layout_version: u64,
}

/// The committed rounds of the anchor checkpoint, in order, for one view.
#[derive(Default)]
struct Layout {
    view: Option<ViewKey>,
    /// The round nodes of the checkpoint. Rounds with no lines count too.
    nodes: Vec<NodeId>,
    /// The rounds with lines.
    rounds: Vec<Lines>,
    /// The chapters of each entry of `rounds`.
    chapters: Vec<Arc<ChapterMap>>,
    /// The slot of each entry of `rounds`.
    slots: Vec<usize>,
    /// The first row of each entry of `rounds`.
    starts: Vec<usize>,
    height: usize,
}

/// The round in flight.
#[derive(Default)]
struct Live {
    /// The streaming revision that `blocks` shows, or `Some(None)` when the view shows
    /// no round in flight. `None` forces a sync.
    revision: Option<Option<u64>>,
    view: Option<ViewKey>,
    blocks: Vec<Block>,
    /// The chapters of `blocks`, with rows relative to the first row of the live round.
    chapters: ChapterMap,
    /// Increases each time that `blocks` changes.
    version: u64,
}

/// The lines of one item.
struct Block {
    fingerprint: u64,
    lines: Vec<Line<'static>>,
    anchor: Option<Anchor>,
}

/// What a tool call block offers to a chapter map.
struct Anchor {
    call_id: String,
    cmd_id: Option<String>,
}

impl Default for TranscriptView {
    fn default() -> Self {
        Self::new(None)
    }
}

impl TranscriptView {
    pub fn new(target: Option<WorkerId>) -> Self {
        Self {
            target,
            scroll: ScrollState::default(),
            session: None,
            anchor: None,
            rounds: HashMap::new(),
            layout: Layout::default(),
            live: Live::default(),
            layout_version: 0,
            hop: None,
            reveal: None,
            pending: None,
            #[cfg(debug_assertions)]
            audits: 0,
        }
    }

    /// Start at the bottom, unless a chapter is pending.
    pub fn on_show(&mut self) {
        if self.pending.is_none() {
            self.scroll.bottom();
        }
    }

    /// Open at `target` at the next render. A command target also starts the reveal.
    pub fn open_at(&mut self, target: ChapterTarget) {
        self.reveal = match &target {
            ChapterTarget::Command { slot, cmd_id } => Some(Reveal {
                slot: *slot,
                cmd: cmd_hash(cmd_id),
            }),
            _ => None,
        };
        self.pending = Some(target);
        self.hop = None;
    }

    /// End the reveal.
    pub fn clear_reveal(&mut self) {
        self.reveal = None;
        self.pending = None;
    }

    /// Scroll to the pending chapter, if any. Runs after the sync, because rows move with
    /// the width, the detail and the reveal. A target that has no rows scrolls to the
    /// bottom: the round can be gone after an undo.
    fn resolve_pending(&mut self) {
        let Some(target) = self.pending.take() else {
            return;
        };
        let (slot, pick): (_, fn(&ChapterMap) -> usize) = match &target {
            ChapterTarget::Top => return self.scroll.top(),
            ChapterTarget::First(slot) | ChapterTarget::Command { slot, .. } => {
                (*slot, |chapters| chapters.first)
            }
            ChapterTarget::Last(slot) => (*slot, |chapters| chapters.last),
        };
        let found = self
            .start_of(slot)
            .zip(self.chapters(slot))
            .map(|(start, chapters)| {
                let row = match &target {
                    ChapterTarget::Command { cmd_id, .. } => chapters.by_cmd.get(cmd_id),
                    _ => None,
                };
                start + row.copied().unwrap_or_else(|| pick(chapters))
            });
        match found {
            Some(row) => {
                self.scroll.to(row);
                self.hop = Some(Hop {
                    row,
                    layout_version: self.layout_version,
                });
            }
            None => self.scroll.bottom(),
        }
    }

    /// A plain scroll anchors the next chapter hop to the view again.
    pub fn on_scroll(&mut self, scroll: Scroll) {
        self.hop = None;
        self.scroll.process(scroll);
    }

    /// The first row in the view of each chapter of each round, in order.
    fn chapter_rows(&self) -> Vec<usize> {
        let mut rows = Vec::new();
        for slot in 0..=self.live_slot() {
            let (Some(start), Some(chapters)) = (self.start_of(slot), self.chapters(slot)) else {
                continue;
            };
            let found = [chapters.first, chapters.last]
                .into_iter()
                .chain(chapters.by_call.values().copied())
                .chain(chapters.by_cmd.values().copied());
            rows.extend(found.map(|row| start + row));
        }
        rows.sort_unstable();
        rows.dedup();
        rows
    }

    /// Scroll to the next chapter, or to the previous one. The first hop starts from the top
    /// of the view, and each further hop starts from the chapter of the hop before. A plain
    /// scroll, or a change of the layout, anchors to the view again. The ends do not wrap.
    ///
    /// Returns `false`, and does nothing, when the view has no chapter.
    pub fn step_chapter(&mut self, forward: bool) -> bool {
        let rows = self.chapter_rows();
        if rows.is_empty() {
            return false;
        }
        let from = match self.hop {
            Some(hop) if hop.layout_version == self.layout_version => hop.row,
            _ => self.scroll.offset,
        };
        let target = if forward {
            rows.iter().copied().find(|&row| row > from)
        } else {
            rows.iter().rev().copied().find(|&row| row < from)
        };
        if let Some(row) = target {
            self.scroll.to(row);
            self.hop = Some(Hop {
                row,
                layout_version: self.layout_version,
            });
        }
        true
    }

    /// Draw the view in a [`column`] of `area`.
    pub fn render(&mut self, frame: &mut Frame, area: Rect, data: &AppData, anchor: &CheckpointId) {
        let area = column(area, COLUMN_WIDTH);
        self.sync(data, anchor, area.width);
        self.resolve_pending();
        self.scroll.readjust(area.height, self.height());
        draw_lines(
            frame,
            area,
            self.rows(self.scroll.offset).map(|(_, line)| line),
        );
    }

    pub fn scroll(&self) -> &ScrollState {
        &self.scroll
    }

    /// The round node IDs of the checkpoint, as of the last sync.
    pub fn nodes(&self) -> &[NodeId] {
        &self.layout.nodes
    }

    /// The slot of the round in flight.
    pub fn live_slot(&self) -> usize {
        self.layout.nodes.len()
    }

    /// The chapters of `slot`. `None` for a slot with no rows.
    pub fn chapters(&self, slot: usize) -> Option<&ChapterMap> {
        if slot == self.live_slot() {
            return (self.live_height() > 0).then_some(&self.live.chapters);
        }
        let entry = self.layout.slots.binary_search(&slot).ok()?;
        Some(&self.layout.chapters[entry])
    }

    /// Change counters: the first for the committed rounds, the second for the round in flight.
    pub fn versions(&self) -> (u64, u64) {
        (self.layout_version, self.live.version)
    }

    /// Each row of each round, as `(slot, row, line)`. Separators are in no round.
    pub fn located_rows(&self) -> impl Iterator<Item = (usize, usize, &Line<'static>)> {
        self.segments().flat_map(|(slot, base, lines)| {
            lines
                .iter()
                .enumerate()
                .map(move |(row, line)| (slot, base + row, line))
        })
    }

    /// The first row of `slot` in the view. `None` for a slot with no rows.
    pub fn start_of(&self, slot: usize) -> Option<usize> {
        if slot == self.live_slot() {
            let live = self.live_height();
            let gap = (self.layout.height > 0) as usize;
            return (live > 0).then_some(self.layout.height + gap);
        }
        let entry = self.layout.slots.binary_search(&slot).ok()?;
        Some(self.layout.starts[entry])
    }

    /// Bring the cache up to date with `data`, for the `anchor` checkpoint. Without a change,
    /// this costs one walk over the node IDs of the checkpoint.
    pub fn sync(&mut self, data: &AppData, anchor: &CheckpointId, width: u16) {
        let view = ViewKey::new(data, width, self.reveal);
        if self.session != Some(data.session.identity()) {
            self.session = Some(data.session.identity());
            self.rounds.clear();
            self.layout = Layout::default();
            self.layout_version += 1;
        }
        if self.anchor.as_ref() != Some(anchor) {
            self.anchor = Some(anchor.clone());
            self.layout = Layout::default();
            self.layout_version += 1;
        }
        if self.layout.view.is_some_and(|old| old.width != width) {
            self.rounds.retain(|(_, cached), _| cached.width == width);
        }

        let nodes = data
            .session
            .tree
            .get(anchor)
            .map_or(&[][..], Checkpoint::nodes);
        let mode = (data.session.tree.get(anchor))
            .map(|c| c.mode.clone())
            .unwrap_or_default();
        let rounds = nodes
            .iter()
            .filter_map(|node| node.round().map(|round| (node.id(), round)));
        let unchanged = self.layout.view == Some(view)
            && self
                .layout
                .nodes
                .iter()
                .eq(rounds.clone().map(|(id, _)| id));
        if !unchanged {
            let mut spare = HashMap::new();
            let mut layout = Layout {
                view: Some(view),
                ..Layout::default()
            };
            for (id, round) in rounds {
                let persona = round.transcript.context.as_ref().map(|c| c.persona.as_str());
                let round_view = (view.at(layout.nodes.len())).of_round(
                    &mode,
                    persona,
                    self.target.as_ref(),
                );
                let rendered = self
                    .rounds
                    .entry((id.clone(), round_view))
                    .or_insert_with(|| {
                        if spare.is_empty() {
                            spare = self.live.take_spare(round_view);
                        }
                        round_lines(round, self.target.as_ref(), round_view, &mut spare)
                    })
                    .clone();
                layout.push(id.clone(), rendered);
            }
            self.layout = layout;
            self.layout_version += 1;
        }

        let live = data.session.cursor == *anchor;
        let revision = live.then(|| data.streaming.revision());
        let live_persona = data.streaming.context(None).map(|c| c.persona.as_str());
        let live_view =
            (view.at(self.live_slot())).of_round(&mode, live_persona, self.target.as_ref());
        self.live.sync(revision, live_view, || {
            data.streaming.active_chat(self.target.as_ref())
        });

        #[cfg(debug_assertions)]
        self.audit(data, nodes, live, view, &mode);
    }

    /// Debug builds only: render cached parts again with no cache, and panic when they
    /// differ. Each sync checks the next committed round of the layout, in turn. Each
    /// [`LIVE_AUDIT_EVERY`]th sync also checks the live round, which changes most often.
    /// A difference means that a cache key misses a render input.
    #[cfg(debug_assertions)]
    fn audit(
        &mut self,
        data: &AppData,
        checkpoint: &[crate::session::checkpoint::Node],
        live: bool,
        view: ViewKey,
        mode: &GameMode,
    ) {
        let target = self.target.as_ref();
        let turn = self.audits;
        self.audits += 1;

        if turn.is_multiple_of(LIVE_AUDIT_EVERY) {
            let messages = if live {
                data.streaming.active_chat(target)
            } else {
                &[]
            };
            let live_persona = data.streaming.context(None).map(|c| c.persona.as_str());
            let live_view = (view.at(self.live_slot())).of_round(mode, live_persona, target);
            let fresh = build_blocks(messages, live_view, &mut Spare::new());
            assert!(
                (fresh.iter().map(|block| &block.lines)).eq(self
                    .live
                    .blocks
                    .iter()
                    .map(|block| &block.lines)),
                "stale transcript cache: the live round differs from a fresh render. \
                 Item::fingerprint or Streaming::revision misses a change."
            );
            assert!(
                chapter_map(&fresh) == self.live.chapters,
                "stale transcript cache: the live chapters differ from a fresh build. \
                 Item::fingerprint or Streaming::revision misses a change."
            );
        }

        let nodes = &self.layout.nodes;
        if nodes.is_empty() {
            return;
        }
        let slot = turn % nodes.len();
        let id = &nodes[slot];
        let round = checkpoint
            .iter()
            .find(|node| node.id() == id)
            .and_then(|node| node.round())
            .expect("the layout lists the round nodes of the anchor checkpoint");
        let persona = round.transcript.context.as_ref().map(|c| c.persona.as_str());
        let view = view.at(slot).of_round(mode, persona, target);
        let fresh = round_lines(round, target, view, &mut Spare::new());
        let cached = &self.rounds[&(id.clone(), view)];
        assert!(
            *fresh.lines == *cached.lines,
            "stale transcript cache: round {id} differs from a fresh render. \
             ViewKey or the reuse by fingerprint misses a render input."
        );
        assert!(
            fresh.chapters == cached.chapters,
            "stale transcript cache: the chapters of round {id} differ from a fresh build. \
             ViewKey misses an input of the chapter rows."
        );
    }

    fn live_height(&self) -> usize {
        self.live.chunks().fold(0, |height, lines| {
            height + (height > 0) as usize + lines.len()
        })
    }

    pub fn height(&self) -> usize {
        let live = self.live_height();
        let gap = (self.layout.height > 0 && live > 0) as usize;
        self.layout.height + gap + live
    }

    /// The parts of the view with no separator inside, as `(slot, first row, lines)`:
    /// each committed round, then each item of the round in flight.
    fn segments(&self) -> impl Iterator<Item = (usize, usize, &[Line<'static>])> {
        let live_slot = self.live_slot();
        let committed = (self.layout.slots.iter())
            .zip(&self.layout.rounds)
            .map(|(&slot, lines)| (slot, 0, &lines[..]));
        let live = self.live.chunks().scan(0, move |base, lines| {
            let at = *base;
            *base += lines.len() + 1;
            Some((live_slot, at, lines))
        });
        committed.chain(live)
    }

    /// The rows from `offset` on, separators included, with the `(slot, row)` of each.
    /// A separator between two segments has none.
    pub fn rows(
        &self,
        offset: usize,
    ) -> impl Iterator<Item = (Option<(usize, usize)>, &Line<'static>)> {
        let first = self
            .layout
            .starts
            .partition_point(|&start| start <= offset)
            .saturating_sub(1);
        let skip = offset - self.layout.starts.get(first).copied().unwrap_or(0);
        self.segments()
            .skip(first)
            .enumerate()
            .flat_map(|(i, (slot, base, lines))| {
                let rows = (lines.iter().enumerate())
                    .map(move |(row, line)| (Some((slot, base + row)), line));
                (i > 0).then_some((None, &BLANK)).into_iter().chain(rows)
            })
            .skip(skip)
    }
}

impl Layout {
    fn push(&mut self, id: NodeId, rendered: Rendered) {
        let Rendered { lines, chapters } = rendered;
        let slot = self.nodes.len();
        self.nodes.push(id);
        if lines.is_empty() {
            return;
        }
        self.chapters.push(chapters);
        self.slots.push(slot);
        if self.height > 0 {
            self.height += 1;
        }
        self.starts.push(self.height);
        self.height += lines.len();
        self.rounds.push(lines);
    }
}

impl Live {
    /// Show the round at `revision`, or no round with `None`.
    fn sync<'a>(
        &mut self,
        revision: Option<u64>,
        view: ViewKey,
        messages: impl FnOnce() -> &'a [Message],
    ) {
        if self.revision == Some(revision) && self.view == Some(view) {
            return;
        }
        let mut spare = self.take_spare(view);
        self.blocks = match revision {
            Some(_) => build_blocks(messages(), view, &mut spare),
            None => Vec::new(),
        };
        self.chapters = chapter_map(&self.blocks);
        self.version += 1;
        self.revision = Some(revision);
        self.view = Some(view);
    }

    /// Hand the lines of the live round over for reuse, by fingerprint.
    /// The live round renders again at its next sync.
    fn take_spare(&mut self, view: ViewKey) -> Spare {
        self.revision = None;
        self.chapters = ChapterMap::default();
        if self.view.map(ViewKey::plain) != Some(view.plain()) {
            self.blocks.clear();
        }
        self.blocks
            .drain(..)
            .map(|block| (block.fingerprint, block.lines))
            .collect()
    }

    fn chunks(&self) -> impl Iterator<Item = &[Line<'static>]> {
        self.blocks
            .iter()
            .map(|block| block.lines.as_slice())
            .filter(|lines| !lines.is_empty())
    }
}

/// The lines of the items of one agent in `round`, with separators.
fn round_lines(
    round: &Round,
    target: Option<&WorkerId>,
    view: ViewKey,
    spare: &mut Spare,
) -> Rendered {
    let messages = round.transcript.messages_of(target);
    let blocks = build_blocks(messages.map_or(&[], Vec::as_slice), view, spare);
    let chapters = Arc::new(chapter_map(&blocks));
    let lines = join(blocks.into_iter().map(|block| block.lines)).into();
    Rendered { lines, chapters }
}

/// The chapters of `blocks`. A block starts after the last row of the block before it and
/// one separator, as [`join`] and [`TranscriptView::segments`] place it.
fn chapter_map(blocks: &[Block]) -> ChapterMap {
    let mut map = ChapterMap::default();
    let mut row = 0;
    let mut first = true;
    for block in blocks.iter().filter(|block| !block.lines.is_empty()) {
        if first {
            map.first = row;
            first = false;
        }
        map.last = row;
        if let Some(anchor) = &block.anchor {
            map.by_call.insert(anchor.call_id.clone(), row);
            if let Some(cmd_id) = &anchor.cmd_id {
                map.by_cmd.insert(cmd_id.clone(), row);
            }
        }
        row += block.lines.len() + 1;
    }
    map
}

/// One item of each message content, in order. A paired tool result renders
/// with its tool call, so it makes no item of its own.
fn build_blocks(messages: &[Message], view: ViewKey, spare: &mut Spare) -> Vec<Block> {
    items(messages)
        .into_iter()
        .map(|item| {
            let fingerprint = item.fingerprint(view);
            let lines = spare
                .remove(&fingerprint)
                .unwrap_or_else(|| item.lines(view));
            let anchor = item.anchor();
            Block {
                fingerprint,
                lines,
                anchor,
            }
        })
        .collect()
}

/// The lines of all items, with one separator row between two items.
fn join(items: impl IntoIterator<Item = Vec<Line<'static>>>) -> Vec<Line<'static>> {
    let mut out = Vec::new();
    for lines in items {
        if lines.is_empty() {
            continue;
        }
        if !out.is_empty() {
            out.push(BLANK.clone());
        }
        out.extend(lines);
    }
    out
}

/// One renderable unit of a transcript.
enum Item<'a> {
    System(&'a str),
    UserText(&'a str),
    Note(&'a str),
    /// A tool result with no tool call in the same transcript.
    Result(&'a ToolResult),
    Text(&'a str),
    Reasoning(&'a Reasoning),
    ToolCall(&'a ToolCall, Option<&'a ToolResult>),
}

fn items(messages: &[Message]) -> Vec<Item<'_>> {
    let mut calls = HashMap::new();
    for message in messages {
        if let Message::Assistant { content, .. } = message {
            for item in content {
                if let AssistantContent::ToolCall { tool_call } = item {
                    calls.insert(tool_call.internal_call_id.as_str(), None);
                }
            }
        }
    }
    for message in messages {
        if let Message::User { content } = message {
            for item in content {
                if let UserContent::ToolResult { result } = item
                    && let Some(slot) = calls.get_mut(result.internal_call_id.as_str())
                {
                    *slot = Some(result);
                }
            }
        }
    }

    let mut out = Vec::new();
    for message in messages {
        match message {
            Message::System { content } => out.push(Item::System(content)),
            Message::User { content } => out.extend(content.iter().filter_map(|item| {
                match item {
                    UserContent::Text { text } => Some(Item::UserText(text)),
                    UserContent::Note { text } | UserContent::Action { text, .. } => {
                        Some(Item::Note(text))
                    }
                    UserContent::ToolResult { result } => (!calls
                        .contains_key(result.internal_call_id.as_str()))
                    .then_some(Item::Result(result)),
                }
            })),
            Message::Assistant { content, .. } => out.extend(content.iter().map(|item| {
                match item {
                    AssistantContent::Text { text, .. } => Item::Text(text),
                    AssistantContent::Reasoning { reasoning } => Item::Reasoning(reasoning),
                    AssistantContent::ToolCall { tool_call } => Item::ToolCall(
                        tool_call,
                        calls
                            .get(tool_call.internal_call_id.as_str())
                            .copied()
                            .flatten(),
                    ),
                }
            })),
        }
    }
    out
}

impl Item<'_> {
    /// A hash of everything that the lines of this item depend on, apart from the view.
    /// When [`Item::lines`] reads a new field, hash it here too: two items with the same
    /// fingerprint share their lines.
    fn fingerprint(&self, view: ViewKey) -> u64 {
        let mut hasher = DefaultHasher::new();
        std::mem::discriminant(self).hash(&mut hasher);
        match self {
            Item::System(text) | Item::UserText(text) | Item::Note(text) | Item::Text(text) => {
                text.hash(&mut hasher)
            }
            Item::Result(result) => hash_result(result, &mut hasher),
            Item::Reasoning(reasoning) => {
                reasoning.redacted.hash(&mut hasher);
                reasoning.text.hash(&mut hasher);
            }
            Item::ToolCall(call, result) => {
                call.function.name.hash(&mut hasher);
                hash_json(&call.function.arguments, &mut hasher);
                result.is_some().hash(&mut hasher);
                if let Some(result) = result {
                    hash_result(result, &mut hasher);
                }
                self.revealed(view).hash(&mut hasher);
            }
        }
        hasher.finish()
    }

    /// `true` for the tool call block that the reveal of `view` names.
    fn revealed(&self, view: ViewKey) -> bool {
        let Some(reveal) = view.reveal else {
            return false;
        };
        self.cmd_id()
            .is_some_and(|cmd_id| cmd_hash(cmd_id) == reveal.cmd)
    }

    /// The command that the result of this tool call stamps, if any.
    /// Reads the raw result text, never the rendered lines.
    fn cmd_id(&self) -> Option<&str> {
        let Item::ToolCall(_, Some(result)) = self else {
            return None;
        };
        result.content.iter().find_map(|item| match item {
            ToolResultContent::Text { text } => find_cmd_stamp(text),
        })
    }

    /// The tool call of this item, with the command that its result stamps, if any.
    fn anchor(&self) -> Option<Anchor> {
        let Item::ToolCall(call, _) = self else {
            return None;
        };
        Some(Anchor {
            call_id: call.internal_call_id.clone(),
            cmd_id: self.cmd_id().map(str::to_owned),
        })
    }

    fn lines(&self, view: ViewKey) -> Vec<Line<'static>> {
        let width = view.width.into();
        match self {
            Item::ToolCall(..) | Item::Reasoning(_) | Item::Result(_) if view.public => Vec::new(),
            Item::System(text) | Item::Text(text) => {
                markdown::wrapped(text, width, Style::default())
            }
            Item::UserText(text) => box_lines(
                Text::from(markdown::wrapped(
                    text,
                    box_inner(width),
                    Style::default().bg(Color::Black),
                )),
                width,
                Style::default().bg(Color::Black),
            ),
            Item::Note(text) => note_lines(text, width, !view.show_tool_calls),
            Item::Result(result) if view.show_tool_calls => result_lines(result, width),
            Item::Result(_) => Vec::new(),
            Item::Reasoning(_) if !view.show_reasoning => {
                vec![Line::from("Thinking…").fg(Color::DarkGray).italic()]
            }
            Item::Reasoning(reasoning) if reasoning.redacted => {
                vec![
                    Line::from("<Redacted thinking>")
                        .fg(Color::Magenta)
                        .italic(),
                ]
            }
            Item::Reasoning(reasoning) if reasoning.text.trim().is_empty() => {
                vec![
                    Line::from("<Empty thinking block>")
                        .fg(Color::DarkGray)
                        .italic(),
                ]
            }
            Item::Reasoning(reasoning) => markdown::wrapped(
                &reasoning.text,
                width,
                Style::default().fg(Color::Gray).italic(),
            ),
            Item::ToolCall(call, result) => {
                tool_call_lines(call, *result, view, self.revealed(view))
            }
        }
    }
}

fn hash_result(result: &ToolResult, hasher: &mut DefaultHasher) {
    result.is_error.hash(hasher);
    for item in &result.content {
        match item {
            ToolResultContent::Text { text } => text.hash(hasher),
        }
    }
}

/// Hash a JSON value through its compact serialization, with no allocation.
fn hash_json(value: &serde_json::Value, hasher: &mut DefaultHasher) {
    struct Sink<'a>(&'a mut DefaultHasher);

    impl std::io::Write for Sink<'_> {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0.write(buf);
            Ok(buf.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    serde_json::to_writer(Sink(hasher), value).ok();
    hasher.write_u8(0xff);
}

/// The lines of a tool call. A revealed block shows its arguments and result at any detail
/// level, with a dot in front of its label when the detail alone would fold it.
fn tool_call_lines(
    call: &ToolCall,
    result: Option<&ToolResult>,
    view: ViewKey,
    revealed: bool,
) -> Vec<Line<'static>> {
    let errored = result.is_some_and(|r| r.is_error);
    let status = match result {
        Some(_) if errored => {
            Span::styled(format!("{} Failed", icons::failure()), Color::Red).bold()
        }
        Some(_) => Span::styled("Done", Color::DarkGray),
        None => Span::styled("Running…", Color::Yellow).bold(),
    };
    let name_style = if errored {
        Style::new().fg(Color::Red).add_modifier(Modifier::BOLD)
    } else {
        Style::new().fg(Color::Green).add_modifier(Modifier::BOLD)
    };
    let mut label = vec![
        "Tool call: ".gray().bold(),
        Span::styled(call.function.name.clone(), name_style),
        MID_DOT.to_span(),
        status,
    ];

    if !view.show_tool_calls {
        if !revealed {
            return vec![Line::from(label)];
        }
        label.insert(0, Span::styled(format!("{} ", icons::dot()), Color::Cyan));
    }

    let width = view.width.into();
    let mut lines = bordered_lines(
        json_text(&call.function.arguments),
        width,
        Some(label),
        TOOL_BORDER,
        TOOL_CONTENT,
    );
    // The result hugs its call: no blank line between the two frames.
    if let Some(result) = result {
        lines.extend(result_lines(result, width));
    }
    lines
}

/// An engine note: a bordered box with the `engine` label, apart from the text of the user.
/// A folded note shows only its message, see [`split_note`]. When the message has more
/// than [`FOLDED_NOTE_LINES`] rows, it keeps the first rows and ends with an ellipsis.
fn note_lines(text: &str, width: usize, folded: bool) -> Vec<Line<'static>> {
    let border = Style::new().fg(Color::Magenta);
    let base = Style::new().italic().fg(Color::Gray);
    let inner = bordered_inner(width);
    let shown = match split_note(text) {
        (_, Some(message)) if folded => message,
        _ => text,
    };
    let mut content = markdown::wrapped(shown, inner, base);
    if folded && content.len() > FOLDED_NOTE_LINES {
        content.truncate(FOLDED_NOTE_LINES);
        content.push(Line::from("…"));
    }
    bordered_lines(
        Text::from(content),
        width,
        Some(vec![Span::styled("engine", border.bold())]),
        border,
        base,
    )
}

/// Bordered rendering of a tool result.
fn result_lines(result: &ToolResult, width: usize) -> Vec<Line<'static>> {
    let style = if result.is_error {
        Style::new().fg(Color::Red)
    } else {
        TOOL_BORDER
    };
    let mut lines = Vec::new();
    for item in &result.content {
        match item {
            ToolResultContent::Text { text } => {
                lines.extend(bordered_lines(
                    Text::from(markdown::wrapped(text, bordered_inner(width), TOOL_CONTENT)),
                    width,
                    Some(vec![Span::styled("Result", style.bold())]),
                    style,
                    TOOL_CONTENT,
                ));
            }
        }
    }
    lines
}
