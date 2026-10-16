//! The main menu. Esc on the Hub opens it. The menu holds its sub-menus, so the
//! popup slot of the app has one owner for each of them.
//!
//! A key bind can open a sub-menu directly. Such a sub-menu is standalone:
//! Esc closes the whole menu, not only the sub-menu.

use ratatui::prelude::*;
use ratatui::widgets::{Block, BorderType, Borders, Clear};
use unicode_width::UnicodeWidthStr;

use crate::action::{Action, Edit, Select};
use crate::components::export::{self, Export};
use crate::components::sessions::{self, Sessions};
use crate::components::settings::SettingsMenu;
use crate::shortcut::{SHORTCUTS, Shortcut};
use crate::state::{AppData, Effect};
use crate::ui::{INTERACTIVE, SELECTED};

/// The display width of each menu button.
const BUTTON_WIDTH: usize = 30;

/// The display width of the icon column.
const ICON_WIDTH: usize = 2;

/// Resume, then one entry for each shortcut.
pub const ENTRY_COUNT: usize = SHORTCUTS.len() + 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Entry {
    Resume,
    Shortcut(Shortcut),
}

impl Entry {
    fn at(at: usize) -> Option<Entry> {
        match at.checked_sub(1) {
            None => Some(Entry::Resume),
            Some(at) => SHORTCUTS.get(at).copied().map(Entry::Shortcut),
        }
    }

    fn all() -> impl Iterator<Item = Entry> {
        std::iter::once(Entry::Resume).chain(SHORTCUTS.map(Entry::Shortcut))
    }

    fn icon(self) -> &'static str {
        match self {
            Entry::Resume => "",
            Entry::Shortcut(shortcut) => shortcut.icon(),
        }
    }

    fn label(self) -> &'static str {
        match self {
            Entry::Resume => "Resume",
            Entry::Shortcut(shortcut) => shortcut.label(),
        }
    }

    fn bind(self) -> String {
        match self {
            Entry::Resume => "Esc".to_string(),
            Entry::Shortcut(shortcut) => format!("Ctrl+{}", shortcut.key()),
        }
    }

    pub fn enabled(self, data: &AppData) -> bool {
        match self {
            Entry::Resume => true,
            Entry::Shortcut(shortcut) => shortcut.enabled(data),
        }
    }

    fn effect(self) -> Effect {
        let Entry::Shortcut(shortcut) = self else {
            return Effect::ClosePopup;
        };
        match shortcut {
            Shortcut::Open => Effect::OpenSubMenu(Sub::Open),
            Shortcut::Save => Effect::OpenSubMenu(Sub::Save),
            Shortcut::Import => Effect::OpenSubMenu(Sub::Import),
            Shortcut::Export => Effect::OpenSubMenu(Sub::Export),
            Shortcut::Settings => Effect::OpenSubMenu(Sub::Settings),
            Shortcut::Console => Effect::ShowConsole,
            Shortcut::Help => Effect::ShowHelp,
            Shortcut::Quit => Effect::Quit,
        }
    }
}

/// Names a sub-menu, without its state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sub {
    Open,
    Save,
    Import,
    Export,
    Settings,
}

pub enum SubMenu {
    Sessions(Sessions),
    Export(Export),
    Settings(Box<SettingsMenu>),
}

impl SubMenu {
    pub fn kind(&self) -> Sub {
        match self {
            SubMenu::Sessions(sessions) => match sessions.mode() {
                sessions::Mode::Open => Sub::Open,
                sessions::Mode::Save => Sub::Save,
            },
            SubMenu::Export(export) => match export.mode() {
                export::Mode::Export => Sub::Export,
                export::Mode::Import => Sub::Import,
            },
            SubMenu::Settings(..) => Sub::Settings,
        }
    }
}

/// A new menu has its cursor on Resume.
#[derive(Default)]
pub struct Menu {
    cursor: usize,
    sub: Option<SubMenu>,
    standalone: bool,
}

impl Menu {
    /// A menu that shows only `sub`. Esc closes the whole menu.
    pub fn standalone(sub: SubMenu) -> Self {
        Self {
            cursor: 0,
            sub: Some(sub),
            standalone: true,
        }
    }

    /// Show `sub` in place of the open sub-menu or the entry list.
    pub fn open(&mut self, sub: SubMenu) {
        self.sub = Some(sub);
    }

    pub fn sub(&self) -> Option<&SubMenu> {
        self.sub.as_ref()
    }

    pub fn is_standalone(&self) -> bool {
        self.standalone
    }

    pub fn cursor(&self) -> Entry {
        Entry::at(self.cursor).unwrap_or(Entry::Resume)
    }

    pub fn sessions_mut(&mut self) -> Option<&mut Sessions> {
        match &mut self.sub {
            Some(SubMenu::Sessions(sessions)) => Some(sessions),
            _ => None,
        }
    }

    pub fn export_mut(&mut self) -> Option<&mut Export> {
        match &mut self.sub {
            Some(SubMenu::Export(export)) => Some(export),
            _ => None,
        }
    }

    pub fn settings_mut(&mut self) -> Option<&mut SettingsMenu> {
        match &mut self.sub {
            Some(SubMenu::Settings(settings)) => Some(settings),
            _ => None,
        }
    }

    /// Close the sub-menu. Returns false when the whole menu closes:
    /// with no sub-menu, or with a standalone one.
    pub fn leave_sub(&mut self) -> bool {
        self.sub.take().is_some() && !self.standalone
    }

    /// Esc. The settings close their model list or sign-in first. The pickers cancel a
    /// delete first. Returns false when the whole menu closes.
    pub fn on_close(&mut self) -> bool {
        let inner = match &mut self.sub {
            Some(SubMenu::Settings(settings)) => settings.on_close(),
            Some(SubMenu::Sessions(sessions)) => sessions.on_close(),
            Some(SubMenu::Export(export)) => export.on_close(),
            None => false,
        };
        inner || self.leave_sub()
    }

    pub fn on_action(&mut self, action: Action, data: &AppData) -> Option<Effect> {
        match &mut self.sub {
            Some(SubMenu::Sessions(sessions)) => sessions.on_action(action, data),
            Some(SubMenu::Export(export)) => export.on_action(action, data),
            Some(SubMenu::Settings(settings)) => settings.on_action(action),
            None => self.on_list_action(action, data),
        }
    }

    fn on_list_action(&mut self, action: Action, data: &AppData) -> Option<Effect> {
        let entry = match action {
            Action::Select(Select::Up | Select::Prev) | Action::Edit(Edit::Type('k')) => {
                self.cursor = self.cursor.saturating_sub(1);
                return None;
            }
            Action::Select(Select::Down | Select::Next) | Action::Edit(Edit::Type('j')) => {
                self.cursor = (self.cursor + 1).min(ENTRY_COUNT - 1);
                return None;
            }
            Action::Submit | Action::Edit(Edit::Type(' ')) => self.cursor(),
            Action::Edit(Edit::Type(digit)) => {
                let at = digit.to_digit(10)?.checked_sub(1)? as usize;
                let entry = Entry::at(at)?;
                self.cursor = at;
                entry
            }
            _ => return None,
        };
        entry.enabled(data).then(|| entry.effect())
    }

    pub fn render(&self, frame: &mut Frame, data: &AppData) {
        match &self.sub {
            Some(SubMenu::Sessions(sessions)) => sessions.render(frame, data),
            Some(SubMenu::Export(export)) => export.render(frame, data),
            Some(SubMenu::Settings(settings)) => settings.render(frame),
            None => self.render_list(frame, data),
        }
    }

    fn render_list(&self, frame: &mut Frame, data: &AppData) {
        let frame_area = frame.area();
        let width = frame_area.width.min(BUTTON_WIDTH as u16 + 4);
        let height = frame_area.height.min(ENTRY_COUNT as u16 + 2);
        let area = Rect {
            x: frame_area.x + (frame_area.width - width) / 2,
            y: frame_area.y + (frame_area.height - height) / 2,
            width,
            height,
        };

        let block = Block::new()
            .title("Menu".fg(INTERACTIVE).bold())
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .border_style(Style::default().fg(INTERACTIVE));
        let inner = block.inner(area).inner(Margin::new(1, 0));
        frame.render_widget(Clear, area);
        frame.render_widget(block, area);

        let buttons = Entry::all().enumerate().map(|(at, entry)| {
            let style = match (at == self.cursor, entry.enabled(data)) {
                (true, true) => SELECTED.underlined(),
                (true, false) => Style::new()
                    .fg(Color::Black)
                    .bg(Color::DarkGray)
                    .underlined(),
                (false, true) => Style::new().fg(Color::White),
                (false, false) => Style::new().fg(Color::DarkGray),
            };
            Line::styled(button(at + 1, entry), style)
        });
        crate::ui::draw_lines(frame, inner, buttons);
    }
}

/// The number, the icon and the label on the left, the key bind on the right.
fn button(number: usize, entry: Entry) -> String {
    let icon = entry.icon();
    let pad = " ".repeat(ICON_WIDTH.saturating_sub(icon.width()));
    let left = format!("  {number}  {icon}{pad} {}", entry.label());
    let right = format!("{}  ", entry.bind());
    let gap = BUTTON_WIDTH.saturating_sub(left.width() + right.width());
    format!("{left}{}{right}", " ".repeat(gap))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::Session;

    fn data() -> AppData {
        crate::testing::app_data(Session::default())
    }

    fn press(menu: &mut Menu, ch: char) -> Option<Effect> {
        menu.on_action(Action::Edit(Edit::Type(ch)), &data())
    }

    #[test]
    fn each_button_has_the_same_width() {
        for (at, entry) in Entry::all().enumerate() {
            assert_eq!(button(at + 1, entry).width(), BUTTON_WIDTH, "{entry:?}");
        }
    }

    #[test]
    fn the_cursor_stops_at_both_ends() {
        let mut menu = Menu::default();
        press(&mut menu, 'k');
        assert_eq!(menu.cursor(), Entry::Resume);
        for _ in 0..ENTRY_COUNT + 2 {
            press(&mut menu, 'j');
        }
        assert_eq!(menu.cursor(), Entry::Shortcut(Shortcut::Quit));
    }

    #[test]
    fn a_number_uses_its_entry() {
        let mut menu = Menu::default();
        assert!(matches!(
            press(&mut menu, '2'),
            Some(Effect::OpenSubMenu(Sub::Open))
        ));
        assert!(matches!(press(&mut menu, '9'), Some(Effect::Quit)));
        assert!(press(&mut menu, '0').is_none());
        assert_eq!(menu.cursor(), Entry::Shortcut(Shortcut::Quit));
    }

    #[test]
    fn down_then_space_or_enter_uses_open() {
        for submit in [Action::Submit, Action::Edit(Edit::Type(' '))] {
            let mut menu = Menu::default();
            menu.on_action(Action::Select(Select::Down), &data());
            assert!(matches!(
                menu.on_action(submit, &data()),
                Some(Effect::OpenSubMenu(Sub::Open))
            ));
        }
    }

    #[test]
    fn esc_leaves_a_nested_sub_menu_but_closes_a_standalone_one() {
        let mut menu = Menu::default();
        menu.open(SubMenu::Export(Export::new(export::Mode::Export, "")));
        assert!(menu.on_close());
        assert!(menu.sub().is_none());
        assert!(!menu.on_close());

        let mut menu = Menu::standalone(SubMenu::Export(Export::new(export::Mode::Import, "")));
        assert!(!menu.on_close());
    }
}
