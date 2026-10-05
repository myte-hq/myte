use crate::action::Select;

/// Selection state for any pane; allows picking out in a 2d grid using left/right/up/down actions.
/// Panes should each use and limit/wrap each of the selection axes according to its own rules.
///
/// Assumed coordinate space: +Y moves from top to bottom of terminal, +X from left to right.
#[derive(Default)]
pub struct SelectionState {
    /// X-axis selection e.g. colums.
    pub x: i16,
    /// Y-axis selection e.g. rows.
    pub y: i16,
}

impl SelectionState {
    pub fn process(&mut self, event: Select) {
        match event {
            Select::Next => self.down(),
            Select::Prev => self.up(),
            Select::Down => self.down(),
            Select::Up => self.up(),
            Select::Left => self.left(),
            Select::Right => self.right(),
        }
    }

    pub fn up(&mut self) {
        self.y -= 1;
    }

    pub fn down(&mut self) {
        self.y += 1;
    }

    pub fn left(&mut self) {
        self.x -= 1;
    }

    pub fn right(&mut self) {
        self.x += 1;
    }

    pub fn clamp_y(&mut self, min: i16, max: i16) {
        self.y = self.y.clamp(min, max);
    }

    pub fn clamp_x(&mut self, min: i16, max: i16) {
        self.x = self.x.clamp(min, max);
    }

    // Wrap `y` to be within the range of `min` and `max` by snapping to opposite end on overflow.
    pub fn wrap_y(&mut self, min: i16, max: i16) {
        if self.y < min {
            self.y = max;
        }
        if self.y > max {
            self.y = min;
        }
    }

    // Wrap `x` to be within the range of `min` and `max` by snapping to opposite end on overflow.
    pub fn wrap_x(&mut self, min: i16, max: i16) {
        if self.x < min {
            self.x = max;
        }
        if self.x > max {
            self.x = min;
        }
    }
}
