use std::collections::VecDeque;
use std::time::{SystemTime, UNIX_EPOCH};

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style, Stylize};
use ratatui::widgets::{Block, BorderType, Borders, Clear};

use crate::action::{Action, Select};
use crate::state::Effect;

const START_LENGTH: usize = 4;
const GROWTH: usize = 2;
const TURN_BUFFER: usize = 2;
const PELLET_TRIES: usize = 64;

/// Terminal cells are about twice as tall as wide, so this board looks about square.
const BOARD: (u16, u16) = (40, 20);

const HEAD: &str = "█";
const BODY: &str = "▓";
const PELLET: &str = "●";

type Cell = (u16, u16);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Heading {
    Up,
    Down,
    Left,
    Right,
}

impl Heading {
    fn opposite(self) -> Self {
        match self {
            Heading::Up => Heading::Down,
            Heading::Down => Heading::Up,
            Heading::Left => Heading::Right,
            Heading::Right => Heading::Left,
        }
    }

    fn delta(self) -> (i32, i32) {
        match self {
            Heading::Up => (0, -1),
            Heading::Down => (0, 1),
            Heading::Left => (-1, 0),
            Heading::Right => (1, 0),
        }
    }
}

/// The secret snake of the hub. It plays on a fixed board in a popup and wraps at the edges.
/// A bite into its own body starts a new game.
pub struct Snake {
    /// Head first.
    body: VecDeque<Cell>,
    heading: Heading,
    turns: VecDeque<Heading>,
    pellet: Option<Cell>,
    grow: usize,
    score: u32,
    size: (u16, u16),
    seed: u64,
}

impl Default for Snake {
    fn default() -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |at| at.as_nanos() as u64);
        Self::seeded(nanos)
    }
}

impl Snake {
    fn seeded(seed: u64) -> Self {
        Self {
            body: VecDeque::new(),
            heading: Heading::Right,
            turns: VecDeque::new(),
            pellet: None,
            grow: 0,
            score: 0,
            size: (0, 0),
            seed: seed | 1,
        }
    }

    pub fn on_action(&mut self, action: Action) -> Option<Effect> {
        let heading = match action {
            Action::Select(Select::Up) => Heading::Up,
            Action::Select(Select::Down) => Heading::Down,
            Action::Select(Select::Left) => Heading::Left,
            Action::Select(Select::Right) => Heading::Right,
            _ => return None,
        };
        let last = self.turns.back().copied().unwrap_or(self.heading);
        if heading != last && heading != last.opposite() && self.turns.len() < TURN_BUFFER {
            self.turns.push_back(heading);
        }
        None
    }

    /// Move one cell. Returns false when there is no board yet.
    pub fn step(&mut self) -> bool {
        let (width, height) = self.size;
        if width == 0 || height == 0 || self.body.is_empty() {
            return false;
        }
        if let Some(turn) = self.turns.pop_front() {
            self.heading = turn;
        }
        let (dx, dy) = self.heading.delta();
        let (x, y) = self.body[0];
        let next = (
            (i32::from(x) + dx).rem_euclid(i32::from(width)) as u16,
            (i32::from(y) + dy).rem_euclid(i32::from(height)) as u16,
        );
        match self.grow {
            0 => {
                self.body.pop_back();
            }
            _ => self.grow -= 1,
        }
        if self.body.contains(&next) {
            self.score = 0;
            self.spawn();
            return true;
        }
        self.body.push_front(next);
        if self.pellet == Some(next) {
            self.score += 1;
            self.grow += GROWTH;
            self.place_pellet();
        }
        true
    }

    pub fn render(&mut self, frame: &mut Frame) {
        let frame_area = frame.area();
        let width = frame_area.width.min(BOARD.0 + 2);
        let height = frame_area.height.min(BOARD.1 + 2);
        let outer = Rect {
            x: frame_area.x + (frame_area.width - width) / 2,
            y: frame_area.y + (frame_area.height - height) / 2,
            width,
            height,
        };
        let block = Block::new()
            .title(" Escape to close ".bold())
            .title_bottom(format!(" {} ", self.score).green().bold().into_centered_line())
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded);
        let area = block.inner(outer);
        frame.render_widget(Clear, outer);
        frame.render_widget(block, outer);
        self.resize(area.width, area.height);

        let buf = frame.buffer_mut();
        let mut paint = |(x, y): Cell, symbol: &str, color: Color| {
            if let Some(cell) = buf.cell_mut((area.x + x, area.y + y)) {
                cell.set_symbol(symbol).set_style(Style::new().fg(color));
            }
        };
        if let Some(pellet) = self.pellet {
            paint(pellet, PELLET, Color::LightRed);
        }
        for (i, &cell) in self.body.iter().enumerate().rev() {
            match i {
                0 => paint(cell, HEAD, Color::LightGreen),
                _ => paint(cell, BODY, Color::Green),
            }
        }
    }

    /// Fit the board to the popup. The first board spawns the snake.
    fn resize(&mut self, width: u16, height: u16) {
        if self.size == (width, height) || width == 0 || height == 0 {
            return;
        }
        self.size = (width, height);
        if self.body.is_empty() {
            self.spawn();
            return;
        }
        for (x, y) in &mut self.body {
            *x %= width;
            *y %= height;
        }
        if self.pellet.is_none_or(|(x, y)| x >= width || y >= height) {
            self.place_pellet();
        }
    }

    fn spawn(&mut self) {
        let (width, height) = self.size;
        let (cx, cy) = (width / 2, height / 2);
        self.body = (0..START_LENGTH as u16)
            .map(|i| ((cx + width - i % width) % width, cy))
            .collect();
        self.heading = Heading::Right;
        self.turns.clear();
        self.grow = 0;
        self.place_pellet();
    }

    fn place_pellet(&mut self) {
        let (width, height) = self.size;
        let body = &self.body;
        let free = |cell: &Cell| !body.contains(cell);
        let mut pick = None;
        for _ in 0..PELLET_TRIES {
            let roll = roll(&mut self.seed);
            let cell = (
                (roll % u64::from(width)) as u16,
                ((roll >> 32) % u64::from(height)) as u16,
            );
            if free(&cell) {
                pick = Some(cell);
                break;
            }
        }
        self.pellet = pick.or_else(|| {
            (0..height)
                .flat_map(|y| (0..width).map(move |x| (x, y)))
                .find(free)
        });
    }
}

/// Xorshift: enough chance for a pellet.
fn roll(seed: &mut u64) -> u64 {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 7;
    *seed ^= *seed << 17;
    *seed
}
