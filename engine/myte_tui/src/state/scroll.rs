use crate::action::Scroll;

#[derive(Debug, Clone)]
pub struct ScrollState {
    pub offset: usize,
    pub sticky: bool,
    /// Pager mode = `sticky` is always ignored.
    pub pager: bool,
    pub viewport_height: u16,
}

impl Default for ScrollState {
    fn default() -> Self {
        ScrollState {
            offset: 0,
            sticky: true,
            pager: false,
            viewport_height: 0,
        }
    }
}

impl ScrollState {
    const JUMP_FLOOR: u16 = 10;

    pub fn pager() -> Self {
        ScrollState {
            pager: true,
            ..Default::default()
        }
    }

    /// Process a [`Scroll`] user action.
    pub fn process(&mut self, scroll: Scroll) {
        match scroll {
            Scroll::Top => self.top(),
            Scroll::Bottom => self.bottom(),
            Scroll::PageUp => self.page_up(),
            Scroll::PageDown => self.page_down(),
            Scroll::JumpUp => self.jump_up(),
            Scroll::JumpDown => self.jump_down(),
            Scroll::LineUp => self.line_up(),
            Scroll::LineDown => self.line_down(),
            Scroll::WheelUp => self.scroll_up(),
            Scroll::WheelDown => self.scroll_down(),
        }
    }

    pub fn line_up(&mut self) {
        self.offset = self.offset.saturating_sub(1);
        self.sticky = false;
    }

    pub fn line_down(&mut self) {
        self.offset = self.offset.saturating_add(1);
    }

    pub fn scroll_up(&mut self) {
        self.offset = self.offset.saturating_sub(3);
        self.sticky = false;
    }

    pub fn scroll_down(&mut self) {
        self.offset = self.offset.saturating_add(3);
    }

    pub fn page_up(&mut self) {
        self.offset = self.offset.saturating_sub(self.viewport_height.into());
        self.sticky = false;
    }

    pub fn page_down(&mut self) {
        self.offset = self.offset.saturating_add(self.viewport_height.into());
    }

    pub fn jump_up(&mut self) {
        let step = (self.viewport_height / 2).max(Self::JUMP_FLOOR);
        self.offset = self.offset.saturating_sub(step.into());
        self.sticky = false;
    }

    pub fn jump_down(&mut self) {
        let step = (self.viewport_height / 2).max(Self::JUMP_FLOOR);
        self.offset = self.offset.saturating_add(step.into());
    }

    /// Scroll so that `row` is the first visible row. [`Self::readjust`] clamps it.
    pub fn to(&mut self, row: usize) {
        self.offset = row;
        self.sticky = false;
    }

    pub fn top(&mut self) {
        self.offset = 0;
        self.sticky = false;
    }

    pub fn bottom(&mut self) {
        self.sticky = true;
        self.offset = usize::MAX; // readjust clamps to max_scroll
    }

    /// Readjust the scroll state to fit within `[ 0..(max(0, total-height - viewport_height)) ]`.
    /// Call to ensure scrolling stays within bounds and that jump actions use the most recent viewport height.
    pub fn readjust(&mut self, viewport_height: u16, total_height: usize) {
        let max_scroll = total_height.saturating_sub(viewport_height.into());
        if self.sticky && !self.pager {
            self.offset = max_scroll;
        } else if self.offset >= max_scroll {
            self.sticky = true;
            self.offset = max_scroll;
        } else {
            self.offset = self.offset.min(max_scroll);
        }
        self.viewport_height = viewport_height;
    }

    /// The offset for [`ratatui::widgets::Paragraph::scroll`], which counts rows in `u16`.
    pub fn paragraph_scroll(&self) -> (u16, u16) {
        (u16::try_from(self.offset).unwrap_or(u16::MAX), 0)
    }
}
