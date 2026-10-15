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
use myte_dm::session::split_note;
use myte_dm::tools::WorkerId;
use ratatui::prelude::*;
use ratatui::text::ToSpan;

use crate::action::Scroll;
use crate::session::{Checkpoint, CheckpointId, NodeId, Round, SessionIdentity};
use crate::state::{AppData, ScrollState};
use crate::ui::wrap::{bordered_inner, bordered_lines, box_inner, box_lines, wrap_and_tint};
use crate::ui::{MID_DOT, draw_lines, markdown};

const TOOL_BORDER: Style = Style::new().fg(Color::Gray);
const TOOL_CONTENT: Style = Style::new().fg(Color::DarkGray);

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

/// Lines of items, by fingerprint, for reuse by the next render.
type Spare = HashMap<u64, Vec<Line<'static>>>;

/// Everything outside the messages that changes how a transcript renders.
/// [`Item::lines`] gets only this key, so a new setting must enter it to reach the renderer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct ViewKey {
    width: u16,
    show_tool_calls: bool,
    show_reasoning: bool,
}

impl ViewKey {
    fn new(data: &AppData, width: u16) -> Self {
        Self {
            width,
            show_tool_calls: data.show_tool_calls,
            show_reasoning: data.show_reasoning,
        }
    }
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
    /// The lines of each committed round, joined with separators.
    rounds: HashMap<(NodeId, ViewKey), Lines>,
    layout: Layout,
    live: Live,
    /// Increases each time that the layout changes.
    layout_version: u64,
    /// Counts the audits, see [`TranscriptView::audit`].
    #[cfg(debug_assertions)]
    audits: usize,
}

/// The committed rounds of the anchor checkpoint, in order, for one view.
#[derive(Default)]
struct Layout {
    view: Option<ViewKey>,
    /// The round nodes of the checkpoint. Rounds with no lines count too.
    nodes: Vec<NodeId>,
    /// The rounds with lines.
    rounds: Vec<Lines>,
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
    /// Increases each time that `blocks` changes.
    version: u64,
}

/// The lines of one item.
struct Block {
    fingerprint: u64,
    lines: Vec<Line<'static>>,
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
            #[cfg(debug_assertions)]
            audits: 0,
        }
    }

    /// Start at the bottom.
    pub fn on_show(&mut self) {
        self.scroll.bottom();
    }

    pub fn on_scroll(&mut self, scroll: Scroll) {
        self.scroll.process(scroll);
    }

    pub fn render(&mut self, frame: &mut Frame, area: Rect, data: &AppData, anchor: &CheckpointId) {
        self.sync(data, anchor, area.width);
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
        let view = ViewKey::new(data, width);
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
                let lines = self
                    .rounds
                    .entry((id.clone(), view))
                    .or_insert_with(|| {
                        if spare.is_empty() {
                            spare = self.live.take_spare(view);
                        }
                        round_lines(round, self.target.as_ref(), view, &mut spare)
                    })
                    .clone();
                layout.push(id.clone(), lines);
            }
            self.layout = layout;
            self.layout_version += 1;
        }

        let live = data.session.cursor == *anchor;
        let revision = live.then(|| data.streaming.revision());
        self.live.sync(revision, view, || {
            data.streaming.active_chat(self.target.as_ref())
        });

        #[cfg(debug_assertions)]
        self.audit(data, nodes, live, view);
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
            let fresh = build_blocks(messages, view, &mut Spare::new());
            let fresh = fresh.iter().map(|block| &block.lines);
            assert!(
                fresh.eq(self.live.blocks.iter().map(|block| &block.lines)),
                "stale transcript cache: the live round differs from a fresh render. \
                 Item::fingerprint or Streaming::revision misses a change."
            );
        }

        let nodes = &self.layout.nodes;
        let Some(id) = (!nodes.is_empty()).then(|| &nodes[turn % nodes.len()]) else {
            return;
        };
        let round = checkpoint
            .iter()
            .find(|node| node.id() == id)
            .and_then(|node| node.round())
            .expect("the layout lists the round nodes of the anchor checkpoint");
        let fresh = round_lines(round, target, view, &mut Spare::new());
        assert!(
            *fresh == *self.rounds[&(id.clone(), view)],
            "stale transcript cache: round {id} differs from a fresh render. \
             ViewKey or the reuse by fingerprint misses a render input."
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
    fn push(&mut self, id: NodeId, lines: Lines) {
        let slot = self.nodes.len();
        self.nodes.push(id);
        if lines.is_empty() {
            return;
        }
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
        self.version += 1;
        self.revision = Some(revision);
        self.view = Some(view);
    }

    /// Hand the lines of the live round over for reuse, by fingerprint.
    /// The live round renders again at its next sync.
    fn take_spare(&mut self, view: ViewKey) -> Spare {
        self.revision = None;
        if self.view != Some(view) {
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
) -> Lines {
    let messages = round.transcript.messages_of(target);
    let blocks = build_blocks(messages.map_or(&[], Vec::as_slice), view, spare);
    join(blocks.into_iter().map(|block| block.lines)).into()
}

/// One item of each message content, in order. A paired tool result renders
/// with its tool call, so it makes no item of its own.
fn build_blocks(messages: &[Message], view: ViewKey, spare: &mut Spare) -> Vec<Block> {
    items(messages)
        .into_iter()
        .map(|item| {
            let fingerprint = item.fingerprint();
            let lines = spare
                .remove(&fingerprint)
                .unwrap_or_else(|| item.lines(view));
            Block { fingerprint, lines }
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
        if let Message::Assistant { content } = message {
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
                    UserContent::Note { text } => Some(Item::Note(text)),
                    UserContent::ToolResult { result } => (!calls
                        .contains_key(result.internal_call_id.as_str()))
                    .then_some(Item::Result(result)),
                }
            })),
            Message::Assistant { content } => out.extend(content.iter().map(|item| {
                match item {
                    AssistantContent::Text { text } => Item::Text(text),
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
    fn fingerprint(&self) -> u64 {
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
            }
        }
        hasher.finish()
    }

    fn lines(&self, view: ViewKey) -> Vec<Line<'static>> {
        let width = view.width.into();
        match self {
            Item::System(text) | Item::Text(text) => {
                wrap_and_tint(markdown::render(text, width), width, Style::default())
            }
            Item::UserText(text) => box_lines(
                markdown::render(text, box_inner(width)),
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
            Item::Reasoning(reasoning) => wrap_and_tint(
                markdown::render(&reasoning.text, width),
                width,
                Style::default().fg(Color::Gray).italic(),
            ),
            Item::ToolCall(call, result) => tool_call_lines(call, *result, view),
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

fn tool_call_lines(
    call: &ToolCall,
    result: Option<&ToolResult>,
    view: ViewKey,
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
    let label = vec![
        "Tool call: ".gray().bold(),
        Span::styled(call.function.name.clone(), name_style),
        MID_DOT.to_span(),
        status,
    ];

    if !view.show_tool_calls {
        return vec![Line::from(label)];
    }

    let width = view.width.into();
    let mut lines = bordered_lines(
        argument_text(&call.function.arguments),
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
    let mut content = wrap_and_tint(markdown::render(shown, inner), inner, base);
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
                    markdown::render(text, bordered_inner(width)),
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

/// Tool-call arguments as display text.
fn argument_text(args: &serde_json::Value) -> Text<'static> {
    match args {
        // Streaming case: arguments is the raw partial buffer wrapped as a
        // JSON string. Try to parse it as real JSON; if it parses, render
        // the parsed form. If not (partial), show the raw text so the user
        // sees live progress instead of an empty/escaped blob.
        serde_json::Value::String(s) => match serde_json::from_str::<serde_json::Value>(s) {
            Ok(parsed) => argument_text(&parsed),
            Err(_) => Text::raw(s.replace("\\n", "\n")),
        },
        serde_json::Value::Null => Text::default(),
        serde_json::Value::Object(map) if !map.is_empty() => Text::from(record_lines(map, 0)),
        // Scalars, arrays, and the empty object render as pretty JSON,
        // matching the frontend's top-level fallback.
        other => {
            Text::raw(serde_json::to_string_pretty(other).unwrap_or_else(|_| other.to_string()))
        }
    }
}

/// One `key:` row per entry, two columns of indent per nesting level
/// (the frontend's `pl-4`). Scalars ride on the key line; nested
/// records and multiline strings break to indented lines below.
fn record_lines(
    map: &serde_json::Map<String, serde_json::Value>,
    indent: usize,
) -> Vec<Line<'static>> {
    const KEY: Style = Style::new().add_modifier(Modifier::BOLD);
    let pad = "  ".repeat(indent);
    let mut out = Vec::new();

    for (key, value) in map {
        match value {
            serde_json::Value::Object(inner) => {
                out.push(Line::from(vec![
                    Span::raw(pad.clone()),
                    Span::styled(format!("{key}:"), KEY),
                ]));
                out.extend(record_lines(inner, indent + 1));
            }
            // A Line cannot hold '\n', so a multiline string splits:
            // head rides on the key row, body lines indent one level so
            // wrapped prose does not collide visually with sibling keys.
            serde_json::Value::String(s) if s.contains('\n') => {
                let mut parts = s.lines();
                out.push(Line::from(vec![
                    Span::raw(pad.clone()),
                    Span::styled(format!("{key}: "), KEY),
                    Span::raw(parts.next().unwrap_or_default().to_owned()),
                ]));
                let body_pad = "  ".repeat(indent + 1);
                out.extend(parts.map(|part| Line::from(format!("{body_pad}{part}"))));
            }
            scalar => out.push(Line::from(vec![
                Span::raw(pad.clone()),
                Span::styled(format!("{key}: "), KEY),
                scalar_span(scalar),
            ])),
        }
    }
    out
}

/// Scalar mapping of the frontend's `renderValue`: string -> raw,
/// number/bool -> String(v), null -> italic `null` (the `<em>`),
/// arrays and anything else -> compact JSON (the `.otherwise` arm).
fn scalar_span(value: &serde_json::Value) -> Span<'static> {
    match value {
        serde_json::Value::String(s) => Span::raw(s.clone()),
        serde_json::Value::Number(n) => Span::raw(n.to_string()),
        serde_json::Value::Bool(b) => Span::raw(b.to_string()),
        serde_json::Value::Null => {
            Span::styled("null", Style::new().add_modifier(Modifier::ITALIC))
        }
        other => Span::raw(serde_json::to_string(other).unwrap_or_else(|_| other.to_string())),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use myte_dm::event::{HarnessEvent, PromptEvent, StreamEvent};
    use myte_dm::message::ToolFunction;
    use myte_dm::session::{Author, Awaiting, GameMode, RoundEnd};
    use serde_json::json;

    use super::*;
    use crate::session::checkpoint::tests::completed;
    use crate::session::transcript::WorkerRun;
    use crate::session::{Round, Session, Transcript};
    use crate::testing::app_data;

    /// The renderer from before the cache: one pass over all messages.
    fn render_transcript<'a>(
        messages: impl IntoIterator<Item = &'a Message>,
        show_tool_calls: bool,
        show_reasoning: bool,
        width: usize,
    ) -> Vec<Line<'a>> {
        let messages: Vec<&'a Message> = messages.into_iter().collect();

        struct CallView<'a> {
            result: Option<&'a ToolResult>,
        }

        let mut index: HashMap<&'a str, usize> = HashMap::new();
        let mut calls: Vec<CallView<'a>> = Vec::new();

        // Pass 1a: find and mark tool calls
        for &message in &messages {
            let Message::Assistant { content, .. } = message else {
                continue;
            };
            for item in content {
                let AssistantContent::ToolCall { tool_call } = item else {
                    continue;
                };
                let slot = calls.len();
                index.insert(&tool_call.internal_call_id, slot);
                calls.push(CallView { result: None });
            }
        }

        // Pass 1b: find and mark tool results
        for &message in &messages {
            let Message::User { content, .. } = message else {
                continue;
            };
            for item in content {
                let UserContent::ToolResult { result } = item else {
                    continue;
                };
                if let Some(&slot) = index.get(result.internal_call_id.as_str()) {
                    calls[slot].result = Some(result);
                }
            }
        }

        // Pass 2: render messages
        let mut lines = Vec::new();
        for message in messages.into_iter() {
            match message {
                Message::System { content } => {
                    if !lines.is_empty() {
                        lines.push(Line::default());
                    }
                    lines.extend(wrap_and_tint(
                        markdown::render(content, width),
                        width,
                        Style::default(),
                    ));
                }
                Message::User { content } => {
                    for item in content {
                        // A paired result renders next to its tool call.
                        // Only orphans (no call in this transcript) render here.
                        if let UserContent::ToolResult { result } = item
                            && index.contains_key(result.internal_call_id.as_str())
                        {
                            continue;
                        }

                        if !lines.is_empty() {
                            lines.push(Line::default());
                        }

                        match item {
                            UserContent::Text { text } => {
                                lines.extend(box_lines(
                                    markdown::render(text, box_inner(width)),
                                    width,
                                    Style::default().bg(Color::Black),
                                ));
                            }
                            UserContent::Note { text } => {
                                lines.extend(note_lines(text, width, !show_tool_calls))
                            }
                            UserContent::ToolResult { result } => {
                                if show_tool_calls {
                                    lines.extend(result_lines(result, width));
                                }
                            }
                        }
                    }
                }
                Message::Assistant { content } => {
                    for item in content {
                        if !lines.is_empty() {
                            lines.push(Line::default());
                        }
                        match item {
                            AssistantContent::Text { text } => {
                                lines.extend(wrap_and_tint(
                                    markdown::render(text, width),
                                    width,
                                    Style::default(),
                                ));
                            }
                            AssistantContent::Reasoning { reasoning } => {
                                if show_reasoning {
                                    if reasoning.redacted {
                                        lines.push(
                                            Line::from("<Redacted thinking>")
                                                .fg(Color::Magenta)
                                                .italic(),
                                        );
                                    } else if reasoning.text.trim().is_empty() {
                                        lines.push(
                                            Line::from("<Empty thinking block>")
                                                .fg(Color::DarkGray)
                                                .italic(),
                                        );
                                    } else {
                                        lines.extend(wrap_and_tint(
                                            markdown::render(&reasoning.text, width),
                                            width,
                                            Style::default().fg(Color::Gray).italic(),
                                        ));
                                    }
                                } else {
                                    lines
                                        .push(Line::from("Thinking…").fg(Color::DarkGray).italic());
                                }
                            }
                            AssistantContent::ToolCall { tool_call } => {
                                let result = index
                                    .get(tool_call.internal_call_id.as_str())
                                    .and_then(|&s| calls[s].result);

                                let errored = result.is_some_and(|r| r.is_error);
                                let status = if result.is_some() {
                                    if errored {
                                        Span::styled(
                                            format!("{} Failed", icons::failure()),
                                            Color::Red,
                                        )
                                        .bold()
                                    } else {
                                        Span::styled("Done", Color::DarkGray)
                                    }
                                } else {
                                    Span::styled("Running…", Color::Yellow).bold()
                                };

                                let name_style = if errored {
                                    Style::new().fg(Color::Red).add_modifier(Modifier::BOLD)
                                } else {
                                    Style::new().fg(Color::Green).add_modifier(Modifier::BOLD)
                                };

                                let label = vec![
                                    "Tool call: ".gray().bold(),
                                    Span::styled(tool_call.function.name.as_str(), name_style),
                                    MID_DOT.to_span(),
                                    status,
                                ];

                                if show_tool_calls {
                                    lines.extend(bordered_lines(
                                        argument_text(&tool_call.function.arguments),
                                        width,
                                        Some(label),
                                        TOOL_BORDER,
                                        TOOL_CONTENT,
                                    ));

                                    // The result hugs its call: no blank line
                                    // between the two frames.
                                    if let Some(result) = result {
                                        lines.extend(result_lines(result, width));
                                    }
                                } else {
                                    // Keep showing a one-liner when show_tool_calls is off.
                                    lines.push(Line::from(label))
                                }
                            }
                        }
                    }
                }
            };
        }
        lines
    }

    fn call(id: &str, name: &str, arguments: serde_json::Value) -> AssistantContent {
        AssistantContent::ToolCall {
            tool_call: ToolCall {
                id: id.to_string(),
                internal_call_id: id.to_string(),
                function: ToolFunction {
                    name: name.to_string(),
                    arguments,
                },
            },
        }
    }

    fn result(id: &str, text: &str, is_error: bool) -> ToolResult {
        ToolResult {
            id: id.to_string(),
            name: "tool".to_string(),
            internal_call_id: id.to_string(),
            is_error,
            content: vec![ToolResultContent::Text {
                text: text.to_string(),
            }],
        }
    }

    fn text(text: &str) -> AssistantContent {
        AssistantContent::Text {
            text: text.to_string(),
        }
    }

    fn results(items: Vec<ToolResult>) -> Message {
        Message::User {
            content: items
                .into_iter()
                .map(|result| UserContent::ToolResult { result })
                .collect(),
        }
    }

    /// A chat with every kind of item. The tool calls of the round have unique IDs.
    fn chat(n: usize) -> Vec<Message> {
        let (a, b) = (format!("{n}a"), format!("{n}b"));
        vec![
            Message::System {
                content: format!("System note {n}."),
            },
            Message::user_text(&format!("Turn {n}: **where** are we?")),
            Message::User {
                content: vec![UserContent::Note {
                    text: "The user interrupted the previous round.".to_string(),
                }],
            },
            Message::Assistant {
                content: vec![
                    AssistantContent::Reasoning {
                        reasoning: Reasoning {
                            id: None,
                            text: "Look *first*, then move.".to_string(),
                            redacted: false,
                        },
                    },
                    text(
                        "# The gate\n\nThe gate *opens* onto a long road that winds past the old mill and the river.",
                    ),
                    call(
                        &a,
                        "look",
                        json!({ "at": "gate", "notes": "one\ntwo", "deep": { "x": 1 } }),
                    ),
                ],
            },
            results(vec![result(&a, "A tall **gate**.", false)]),
            Message::Assistant {
                content: vec![
                    AssistantContent::Reasoning {
                        reasoning: Reasoning {
                            id: None,
                            text: String::new(),
                            redacted: true,
                        },
                    },
                    call(&b, "move", json!({ "to": 3 })),
                ],
            },
            results(vec![result(&b, "Blocked.", true)]),
            Message::Assistant {
                content: vec![text(
                    "- one\n- two\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n```mermaid\ngraph LR\n    A[Gate] --> B[Old mill]\n```",
                )],
            },
        ]
    }

    pub(crate) fn round(n: usize, worker: Option<&WorkerId>) -> Round {
        let mut transcript = Transcript {
            chat: chat(n),
            ..Default::default()
        };
        if let Some(id) = worker {
            transcript.workers.insert(
                id.clone(),
                WorkerRun {
                    messages: chat(n + 100),
                    ..Default::default()
                },
            );
        }
        Round {
            transcript,
            ..completed()
        }
    }

    fn expected<'a>(data: &'a AppData, target: Option<&WorkerId>, width: u16) -> Vec<Line<'a>> {
        let messages = data
            .session
            .active_chat(target)
            .into_iter()
            .chain(data.streaming.active_chat(target));
        render_transcript(
            messages,
            data.show_tool_calls,
            data.show_reasoning,
            width.into(),
        )
    }

    /// Sync the view, then compare it with the oracle at each offset.
    fn check(view: &mut TranscriptView, data: &AppData, width: u16) {
        view.sync(data, &data.session.cursor, width);
        let expected = expected(data, view.target.as_ref(), width);
        assert_eq!(view.height(), expected.len());
        for offset in 0..=expected.len() {
            let actual: Vec<Line> = view.rows(offset).take(9).map(|(_, l)| l.clone()).collect();
            let wanted: Vec<Line> = expected.iter().skip(offset).take(9).cloned().collect();
            assert_eq!(actual, wanted, "offset {offset} of {}", expected.len());
        }
    }

    fn cached(view: &TranscriptView) -> Vec<Lines> {
        view.layout.rounds.clone()
    }

    fn same(a: &[Lines], b: &[Lines]) -> bool {
        a.len() == b.len() && a.iter().zip(b).all(|(a, b)| Arc::ptr_eq(a, b))
    }

    pub(crate) fn feed(data: &mut AppData, worker_id: Option<&WorkerId>, ev: PromptEvent) {
        let event = StreamEvent::Prompt {
            ev,
            worker_id: worker_id.cloned(),
        };
        data.streaming.on_stream_event(event, &mut data.session);
    }

    pub(crate) fn live_events() -> Vec<PromptEvent> {
        let delta = |text: &str| PromptEvent::TextDelta {
            text: text.to_string(),
        };
        let mut events = vec![
            PromptEvent::ReasoningDelta {
                id: Some("r".to_string()),
                reasoning: "Think".to_string(),
            },
            PromptEvent::ReasoningDelta {
                id: Some("r".to_string()),
                reasoning: "ing hard.".to_string(),
            },
        ];
        events.extend(["# Live", "\n\nThe ", "road **", "bends**", "."].map(delta));
        events.push(PromptEvent::ToolCallBegin {
            name: "look".to_string(),
            internal_call_id: "live".to_string(),
        });
        for part in ["{\"at\":", " \"mill\"", "}"] {
            events.push(PromptEvent::ToolCallDelta {
                text: part.to_string(),
                internal_call_id: "live".to_string(),
            });
        }
        let AssistantContent::ToolCall { tool_call } =
            call("live", "look", json!({ "at": "mill" }))
        else {
            unreachable!()
        };
        events.push(PromptEvent::ToolCall {
            tool_call,
            internal_call_id: "live".to_string(),
        });
        events.push(PromptEvent::ToolResult {
            tool_result: result("live", "An old mill.", false),
            internal_call_id: "live".to_string(),
        });
        events.extend(
            [
                "After",
                " the call.\n\n```mer",
                "maid\ngraph TD\n    A[Gate] -",
                "-> B[Mill]\n``",
                "`\n\nDone.",
            ]
            .map(delta),
        );
        events
    }

    #[test]
    fn committed_rounds_match_a_full_render_in_every_view() {
        let mut session = Session::default();
        for n in 0..3 {
            session.append_round(round(n, None));
        }
        let mut data = app_data(session);
        let mut view = TranscriptView::new(None);
        for width in [24, 61, 90, 61] {
            for (tools, reasoning) in [(false, false), (true, false), (true, true), (false, true)] {
                data.show_tool_calls = tools;
                data.show_reasoning = reasoning;
                check(&mut view, &data, width);
            }
        }
        assert!(view.rounds.keys().all(|(_, view)| view.width == 61));
    }

    #[test]
    fn the_live_round_matches_a_full_render_at_each_event() {
        let mut session = Session::default();
        session.append_round(round(0, None));
        let mut data = app_data(session);
        data.show_tool_calls = true;
        data.show_reasoning = true;
        let mut view = TranscriptView::new(None);
        check(&mut view, &data, 70);

        for event in live_events() {
            feed(&mut data, None, event);
            check(&mut view, &data, 70);
        }

        let end = StreamEvent::End {
            output: crate::state::streaming::tests::output(
                RoundEnd::Completed { op: None },
                Awaiting::Message,
            ),
        };
        data.streaming.on_stream_event(end, &mut data.session);
        check(&mut view, &data, 70);
        assert_eq!(data.session.active_checkpoint().1.rounds().count(), 2);
    }

    #[test]
    fn a_reset_clears_the_live_round() {
        let mut data = app_data(Session::default());
        let mut view = TranscriptView::new(None);
        for event in live_events() {
            feed(&mut data, None, event);
        }
        check(&mut view, &data, 50);
        data.streaming.reset();
        check(&mut view, &data, 50);
        assert_eq!(view.height(), 0);
    }

    #[test]
    fn a_committed_round_takes_its_lines_from_the_live_round() {
        let mut data = app_data(Session::default());
        let mut view = TranscriptView::new(None);
        for event in live_events() {
            feed(&mut data, None, event);
        }
        view.sync(&data, &data.session.cursor, 50);
        let live: Vec<*const Line> = view.live.blocks.iter().map(|b| b.lines.as_ptr()).collect();

        let messages = data.streaming.active_chat(None).to_vec();
        let mut spare = view.live.take_spare(ViewKey::new(&data, 50));
        let blocks = build_blocks(&messages, ViewKey::new(&data, 50), &mut spare);

        assert!(spare.is_empty());
        let reused: Vec<*const Line> = blocks.iter().map(|b| b.lines.as_ptr()).collect();
        assert_eq!(live, reused);
    }

    #[test]
    fn undo_and_redo_reuse_the_cached_rounds() {
        let mut session = Session::default();
        for n in 0..4 {
            session.append_round(round(n, None));
        }
        let mut data = app_data(session);
        let mut view = TranscriptView::new(None);
        check(&mut view, &data, 60);
        let before = cached(&view);

        data.session.undo(&mut String::new());
        data.session.undo(&mut String::new());
        check(&mut view, &data, 60);
        assert!(same(&cached(&view), &before[..2]));

        data.session.redo(&mut String::new());
        data.session.redo(&mut String::new());
        check(&mut view, &data, 60);
        assert!(same(&cached(&view), &before));
    }

    #[test]
    fn an_anchor_off_the_cursor_shows_its_rounds_and_no_live_round() {
        let mut session = Session::default();
        session.append_round(round(0, None));
        let root = session.cursor.clone();
        session.create_checkpoint(
            GameMode::Edit,
            "Gate".to_string(),
            None,
            Author::User,
            false,
        );
        let mut data = app_data(session);
        for event in live_events() {
            feed(&mut data, None, event);
        }
        let mut view = TranscriptView::new(None);

        view.sync(&data, &root, 60);
        let messages = data.session.tree[&root].chat(None);
        let expected = render_transcript(messages, false, false, 60);
        assert_eq!(view.height(), expected.len());
        assert_eq!(view.live_height(), 0);

        view.sync(&data, &data.session.cursor, 60);
        assert!(view.nodes().is_empty());
        assert!(view.live_height() > 0);
    }

    #[test]
    fn checkpoint_moves_reuse_the_cached_rounds() {
        let mut session = Session::default();
        session.append_round(round(0, None));
        let mut data = app_data(session);
        let mut view = TranscriptView::new(None);
        let root = data.session.cursor.clone();
        check(&mut view, &data, 60);
        let parent = cached(&view);

        data.session.create_checkpoint(
            GameMode::Edit,
            "Gate".to_string(),
            None,
            Author::User,
            false,
        );
        data.session.append_round(round(1, None));
        check(&mut view, &data, 60);
        let child = data.session.cursor.clone();

        data.session.move_cursor(&root);
        check(&mut view, &data, 60);
        assert!(same(&cached(&view), &parent));

        data.session.move_cursor(&child);
        check(&mut view, &data, 60);
    }

    /// A loaded session can reuse a node ID of the session it replaces, with other content.
    #[test]
    fn a_new_session_drops_the_cache() {
        let mut session = Session::default();
        session.append_round(round(0, None));
        let mut data = app_data(session);
        let mut view = TranscriptView::new(None);
        check(&mut view, &data, 60);

        let mut file = serde_json::to_value(&data.session).unwrap();
        let text = file
            .pointer_mut("/tree")
            .and_then(|tree| tree.as_object_mut()?.values_mut().next())
            .and_then(|checkpoint| {
                checkpoint.pointer_mut("/nodes/0/kind/transcript/chat/1/content/0/text")
            })
            .unwrap();
        *text = json!("Another session.");
        data.session = serde_json::from_value(file).unwrap();
        check(&mut view, &data, 60);
    }

    /// Each located row is the drawn row at the start of its slot plus its row.
    fn check_located(view: &TranscriptView) {
        let drawn: Vec<&Line> = view.rows(0).map(|(_, line)| line).collect();
        let mut count = 0;
        for (slot, row, line) in view.located_rows() {
            let at = view.start_of(slot).unwrap() + row;
            assert_eq!(drawn[at], line, "slot {slot}, row {row}");
            assert_eq!(view.rows(at).next().unwrap().0, Some((slot, row)));
            count += 1;
        }
        let separators = drawn.iter().filter(|line| ***line == BLANK).count();
        assert!(count + separators >= drawn.len());
    }

    #[test]
    fn located_rows_match_the_drawn_rows() {
        let worker = WorkerId::new();
        let mut session = Session::default();
        session.append_round(round(0, Some(&worker)));
        session.append_round(round(1, None));
        session.append_round(round(2, Some(&worker)));
        let mut data = app_data(session);
        data.show_tool_calls = true;

        let mut master = TranscriptView::new(None);
        let mut scout = TranscriptView::new(Some(worker.clone()));
        master.sync(&data, &data.session.cursor, 60);
        scout.sync(&data, &data.session.cursor, 60);
        assert_eq!(scout.layout.slots, [0, 2]);
        check_located(&master);
        check_located(&scout);

        for event in live_events() {
            feed(&mut data, None, event);
        }
        master.sync(&data, &data.session.cursor, 60);
        assert!(master.located_rows().any(|(slot, ..)| slot == 3));
        check_located(&master);
    }

    #[test]
    fn a_worker_view_shows_the_worker_transcript() {
        let worker = WorkerId::new();
        let mut session = Session::default();
        session.append_round(round(0, Some(&worker)));
        session.append_round(round(1, None));
        let mut data = app_data(session);
        data.show_tool_calls = true;
        let mut view = TranscriptView::new(Some(worker.clone()));
        check(&mut view, &data, 60);

        let start = StreamEvent::Harness {
            ev: HarnessEvent::WorkerStart {
                id: worker.clone(),
                parent_id: None,
                name: "scout".to_string(),
                title: "Scout".to_string(),
                prompt: "Find the mill.".to_string(),
            },
        };
        data.streaming.on_stream_event(start, &mut data.session);
        check(&mut view, &data, 60);
        for event in live_events() {
            feed(&mut data, Some(&worker), event);
            check(&mut view, &data, 60);
        }
    }

    fn note_rows(text: &str, folded: bool) -> Vec<String> {
        note_lines(text, 40, folded)
            .iter()
            .map(|line| {
                line.spans
                    .iter()
                    .map(|span| span.content.as_ref())
                    .collect()
            })
            .collect()
    }

    #[test]
    fn a_folded_note_shows_only_its_message() {
        let note = "Kickoff.\n\n## Context\n\nThe gate opens.\n\n---\n\nWe sneak in.";
        let folded = note_rows(note, true).join("\n");
        assert!(folded.contains("We sneak in."), "{folded}");
        assert!(!folded.contains("The gate opens."), "{folded}");
        assert!(!folded.contains('…'), "{folded}");

        let open = note_rows(note, false).join("\n");
        assert!(open.contains("The gate opens."), "{open}");
        assert!(open.contains("We sneak in."), "{open}");
    }

    #[test]
    fn a_folded_note_keeps_at_most_its_row_cap() {
        let note = (0..20)
            .map(|n| format!("Row {n}."))
            .collect::<Vec<_>>()
            .join("\n\n");
        let open = note_rows(&note, false).len();
        let folded = note_rows(&note, true);
        assert!(folded.len() < open);
        assert!(folded.join("\n").contains('…'));
        assert!(!folded.join("\n").contains("Row 19."));
    }
}
