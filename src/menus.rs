//! The quick panel (Menu button) and the screens it opens: Power and Settings (the Controllers
//! and Add games screens have their own logic). UI-free so the navigation can be unit-tested;
//! main.rs mirrors it into the window.

use crate::Action;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Overlay {
    None,
    Panel,
    Power,
    Settings,
    Controllers,
    AddGames,
    /// The Choose art screen (opened from a game's menu, not the panel).
    Art,
    /// "Quit JustPlay?" (B on the home screen).
    Quit,
    /// "Set up Xbox controller support?": Play on a game that needs the ViGEmBus driver
    /// while it is missing.
    Driver,
    /// The game switcher (Guide button): the running game and the others, to resume or switch.
    Switcher,
}

/// Quick panel tiles, laid out two per row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanelItem {
    Settings,
    Controllers,
    AddGames,
    Emulators,
    Rescan,
    Power,
    /// Puts the launcher away (taskbar) for desktop use; Guide or the taskbar brings it back.
    Minimize,
    Exit,
}

pub const PANEL: [PanelItem; 8] = [
    PanelItem::Settings,
    PanelItem::Controllers,
    PanelItem::AddGames,
    PanelItem::Emulators,
    PanelItem::Rescan,
    PanelItem::Power,
    PanelItem::Minimize,
    PanelItem::Exit,
];
const PANEL_COLUMNS: usize = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PowerItem {
    Sleep,
    Restart,
    ShutDown,
    Cancel,
}

pub const POWER: [PowerItem; 4] = [
    PowerItem::Sleep,
    PowerItem::Restart,
    PowerItem::ShutDown,
    PowerItem::Cancel,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Setting {
    SoundVolume,
    MusicVolume,
    BackgroundDim,
    LauncherScreen,
    GameScreen,
    GameSound,
    AlwaysXbox,
    HideController,
    DesktopControl,
    Language,
}

pub const SETTINGS: [Setting; 10] = [
    Setting::SoundVolume,
    Setting::MusicVolume,
    Setting::BackgroundDim,
    Setting::LauncherScreen,
    Setting::GameScreen,
    Setting::GameSound,
    Setting::AlwaysXbox,
    Setting::HideController,
    Setting::DesktopControl,
    Setting::Language,
];

#[derive(Debug, PartialEq, Eq)]
pub enum MenuEffect {
    Rescan,
    /// The Add games screen opened: look for games on the drives.
    FindGames,
    /// The Add games screen opened on the emulators.
    ShowEmulators,
    Exit,
    Minimize,
    Sleep,
    Restart,
    ShutDown,
    /// Step a setting by -1 or +1.
    Adjust(Setting, i32),
    /// "Set up Xbox controller support?" answered: install the driver, or play without it.
    InstallDriver,
    PlayWithoutDriver,
    /// The switcher's game at this place in its list was chosen.
    SwitchTo(usize),
    /// The switcher was closed without choosing (B, or Guide again).
    LeaveSwitcher,
}

pub struct Menus {
    pub overlay: Overlay,
    pub panel_focus: usize,
    pub power_focus: usize,
    pub settings_focus: usize,
    /// The two-button dialogs: "Quit JustPlay?" (0 Quit, 1 Cancel) and "Set up Xbox
    /// controller support?" (0 Install, 1 Play without it).
    pub dialog_focus: usize,
    pub switcher_focus: usize,
    /// How many games the switcher lists.
    pub switcher_len: usize,
}

impl Menus {
    pub fn new() -> Menus {
        Menus {
            overlay: Overlay::None,
            panel_focus: 0,
            power_focus: 0,
            settings_focus: 0,
            dialog_focus: 1,
            switcher_focus: 0,
            switcher_len: 0,
        }
    }

    /// Opens the game switcher over len games, the first one selected.
    pub fn open_switcher(&mut self, len: usize) {
        self.overlay = Overlay::Switcher;
        self.switcher_len = len;
        self.switcher_focus = 0;
    }

    fn handle_switcher(&mut self, action: Action) -> Vec<MenuEffect> {
        let last = self.switcher_len.saturating_sub(1);
        match action {
            Action::Up | Action::Left => self.switcher_focus = self.switcher_focus.saturating_sub(1),
            Action::Down | Action::Right => self.switcher_focus = (self.switcher_focus + 1).min(last),
            Action::PagePrev => self.switcher_focus = 0,
            Action::PageNext => self.switcher_focus = last,
            Action::Back => {
                self.overlay = Overlay::None;
                return vec![MenuEffect::LeaveSwitcher];
            }
            Action::Confirm if self.switcher_len > 0 => {
                self.overlay = Overlay::None;
                return vec![MenuEffect::SwitchTo(self.switcher_focus)];
            }
            _ => {}
        }
        Vec::new()
    }

    /// Asks before quitting. Cancel is selected: B is often pressed by reflex, so B then A
    /// must not close the launcher.
    pub fn ask_quit(&mut self) {
        self.overlay = Overlay::Quit;
        self.dialog_focus = 1;
    }

    /// Asks to install the Xbox controller driver; Install is selected.
    pub fn ask_driver(&mut self) {
        self.overlay = Overlay::Driver;
        self.dialog_focus = 0;
    }

    /// A two-button dialog: `first` and `second` are what A does on each button; B closes it.
    fn handle_dialog(
        &mut self,
        action: Action,
        first: Option<MenuEffect>,
        second: Option<MenuEffect>,
    ) -> Vec<MenuEffect> {
        match action {
            Action::Left | Action::Up => self.dialog_focus = 0,
            Action::Right | Action::Down => self.dialog_focus = 1,
            Action::Back => self.overlay = Overlay::None,
            Action::Confirm => {
                self.overlay = Overlay::None;
                let chosen = if self.dialog_focus == 0 { first } else { second };
                return chosen.into_iter().collect();
            }
            _ => {}
        }
        Vec::new()
    }

    pub fn is_open(&self) -> bool {
        self.overlay != Overlay::None
    }

    #[cfg(test)]
    pub fn open_panel(&mut self) {
        self.overlay = Overlay::Panel;
    }

    pub fn handle(&mut self, action: Action) -> Vec<MenuEffect> {
        if action == Action::Menu && self.overlay == Overlay::Switcher {
            return Vec::new();
        }
        if action == Action::Menu {
            // The Menu button toggles the panel from anywhere in it.
            self.overlay = if self.overlay == Overlay::None {
                Overlay::Panel
            } else {
                Overlay::None
            };
            return Vec::new();
        }
        match self.overlay {
            Overlay::None => Vec::new(),
            Overlay::Panel => self.handle_panel(action),
            Overlay::Power => self.handle_power(action),
            Overlay::Settings => self.handle_settings(action),
            Overlay::Quit => self.handle_dialog(action, Some(MenuEffect::Exit), None),
            Overlay::Switcher => self.handle_switcher(action),
            Overlay::Driver => self.handle_dialog(
                action,
                Some(MenuEffect::InstallDriver),
                Some(MenuEffect::PlayWithoutDriver),
            ),
            // These screens have their own logic; this only covers leaving them.
            Overlay::Controllers | Overlay::AddGames | Overlay::Art => {
                if action == Action::Back {
                    self.overlay = Overlay::Panel;
                }
                Vec::new()
            }
        }
    }

    fn handle_panel(&mut self, action: Action) -> Vec<MenuEffect> {
        let count = PANEL.len();
        let focus = self.panel_focus;
        match action {
            Action::Left if !focus.is_multiple_of(PANEL_COLUMNS) => self.panel_focus -= 1,
            Action::Right if focus % PANEL_COLUMNS + 1 < PANEL_COLUMNS && focus + 1 < count => {
                self.panel_focus += 1
            }
            Action::Up if focus >= PANEL_COLUMNS => self.panel_focus -= PANEL_COLUMNS,
            // Moving down from a full row onto a shorter last row lands on its last tile.
            Action::Down if focus + PANEL_COLUMNS < count => self.panel_focus += PANEL_COLUMNS,
            Action::Down if focus / PANEL_COLUMNS < (count - 1) / PANEL_COLUMNS => {
                self.panel_focus = count - 1
            }
            Action::Back => self.overlay = Overlay::None,
            Action::Confirm => {
                return match PANEL[focus] {
                    PanelItem::Settings => {
                        self.overlay = Overlay::Settings;
                        self.settings_focus = 0;
                        Vec::new()
                    }
                    PanelItem::Controllers => {
                        self.overlay = Overlay::Controllers;
                        Vec::new()
                    }
                    PanelItem::AddGames => {
                        self.overlay = Overlay::AddGames;
                        vec![MenuEffect::FindGames]
                    }
                    PanelItem::Emulators => {
                        self.overlay = Overlay::AddGames;
                        vec![MenuEffect::ShowEmulators]
                    }
                    PanelItem::Rescan => {
                        self.overlay = Overlay::None;
                        vec![MenuEffect::Rescan]
                    }
                    PanelItem::Power => {
                        self.overlay = Overlay::Power;
                        self.power_focus = 0;
                        Vec::new()
                    }
                    PanelItem::Minimize => {
                        self.overlay = Overlay::None;
                        vec![MenuEffect::Minimize]
                    }
                    PanelItem::Exit => vec![MenuEffect::Exit],
                };
            }
            _ => {}
        }
        Vec::new()
    }

    fn handle_power(&mut self, action: Action) -> Vec<MenuEffect> {
        match action {
            Action::Up => self.power_focus = self.power_focus.saturating_sub(1),
            Action::Down => self.power_focus = (self.power_focus + 1).min(POWER.len() - 1),
            Action::Back => self.overlay = Overlay::Panel,
            Action::Confirm => {
                let effect = match POWER[self.power_focus] {
                    PowerItem::Sleep => MenuEffect::Sleep,
                    PowerItem::Restart => MenuEffect::Restart,
                    PowerItem::ShutDown => MenuEffect::ShutDown,
                    PowerItem::Cancel => {
                        self.overlay = Overlay::Panel;
                        return Vec::new();
                    }
                };
                self.overlay = Overlay::None;
                return vec![effect];
            }
            _ => {}
        }
        Vec::new()
    }

    fn handle_settings(&mut self, action: Action) -> Vec<MenuEffect> {
        let setting = SETTINGS[self.settings_focus];
        match action {
            Action::Up => self.settings_focus = self.settings_focus.saturating_sub(1),
            Action::Down => self.settings_focus = (self.settings_focus + 1).min(SETTINGS.len() - 1),
            Action::Left => return vec![MenuEffect::Adjust(setting, -1)],
            Action::Right => return vec![MenuEffect::Adjust(setting, 1)],
            Action::Back => self.overlay = Overlay::Panel,
            _ => {}
        }
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_button_toggles_the_panel() {
        let mut menus = Menus::new();
        menus.handle(Action::Menu);
        assert_eq!(menus.overlay, Overlay::Panel);
        menus.handle(Action::Menu);
        assert_eq!(menus.overlay, Overlay::None);
    }

    #[test]
    fn panel_grid_navigation_reaches_every_tile() {
        let mut menus = Menus::new();
        menus.open_panel();
        // Rows: Settings Controllers / Add games Emulators / Rescan Power / Minimize Exit.
        menus.handle(Action::Right);
        assert_eq!(PANEL[menus.panel_focus], PanelItem::Controllers);
        menus.handle(Action::Down);
        assert_eq!(PANEL[menus.panel_focus], PanelItem::Emulators);
        menus.handle(Action::Down);
        assert_eq!(PANEL[menus.panel_focus], PanelItem::Power);
        menus.handle(Action::Down);
        assert_eq!(PANEL[menus.panel_focus], PanelItem::Exit);
        menus.handle(Action::Down);
        assert_eq!(PANEL[menus.panel_focus], PanelItem::Exit);
        menus.handle(Action::Left);
        assert_eq!(PANEL[menus.panel_focus], PanelItem::Minimize);
        assert_eq!(menus.handle(Action::Confirm), [MenuEffect::Minimize]);
        assert_eq!(menus.overlay, Overlay::None);
        menus.open_panel();
        menus.handle(Action::Up);
        assert_eq!(PANEL[menus.panel_focus], PanelItem::Rescan);
        menus.handle(Action::Up);
        menus.handle(Action::Up);
        assert_eq!(PANEL[menus.panel_focus], PanelItem::Settings);
        menus.handle(Action::Down);
        assert_eq!(PANEL[menus.panel_focus], PanelItem::AddGames);
    }

    #[test]
    fn power_needs_a_second_deliberate_choice() {
        let mut menus = Menus::new();
        menus.open_panel();
        menus.panel_focus = 5; // Power
        assert!(menus.handle(Action::Confirm).is_empty());
        assert_eq!(menus.overlay, Overlay::Power);
        menus.handle(Action::Down);
        menus.handle(Action::Down);
        assert_eq!(menus.handle(Action::Confirm), [MenuEffect::ShutDown]);
        assert_eq!(menus.overlay, Overlay::None);
    }

    #[test]
    fn cancel_and_back_return_to_the_panel() {
        let mut menus = Menus::new();
        menus.open_panel();
        menus.panel_focus = 5; // Power
        menus.handle(Action::Confirm);
        menus.handle(Action::Back);
        assert_eq!(menus.overlay, Overlay::Panel);
        menus.handle(Action::Confirm);
        menus.power_focus = 3; // Cancel
        assert!(menus.handle(Action::Confirm).is_empty());
        assert_eq!(menus.overlay, Overlay::Panel);
    }

    #[test]
    fn quitting_asks_first_and_cancel_is_selected() {
        let mut menus = Menus::new();
        menus.ask_quit();
        assert_eq!(menus.overlay, Overlay::Quit);
        assert!(
            menus.handle(Action::Confirm).is_empty(),
            "A right away cancels"
        );
        assert_eq!(menus.overlay, Overlay::None);
        menus.ask_quit();
        menus.handle(Action::Back);
        assert_eq!(menus.overlay, Overlay::None);
        menus.ask_quit();
        menus.handle(Action::Left);
        assert_eq!(menus.handle(Action::Confirm), [MenuEffect::Exit]);
    }

    #[test]
    fn the_driver_dialog_installs_plays_without_or_closes() {
        let mut menus = Menus::new();
        menus.ask_driver();
        assert_eq!(menus.overlay, Overlay::Driver);
        assert_eq!(
            menus.handle(Action::Confirm),
            [MenuEffect::InstallDriver],
            "Install is selected"
        );
        assert_eq!(menus.overlay, Overlay::None);
        menus.ask_driver();
        menus.handle(Action::Right);
        assert_eq!(menus.handle(Action::Confirm), [MenuEffect::PlayWithoutDriver]);
        menus.ask_driver();
        assert!(menus.handle(Action::Back).is_empty());
        assert_eq!(menus.overlay, Overlay::None);
    }

    #[test]
    fn the_switcher_moves_chooses_and_leaves() {
        let mut menus = Menus::new();
        menus.open_switcher(3);
        assert_eq!(menus.overlay, Overlay::Switcher);
        menus.handle(Action::Up);
        assert_eq!(menus.switcher_focus, 0);
        menus.handle(Action::Down);
        menus.handle(Action::Down);
        menus.handle(Action::Down);
        assert_eq!(menus.switcher_focus, 2);
        // Menu doesn't swap the switcher for the quick panel.
        assert!(menus.handle(Action::Menu).is_empty());
        assert_eq!(menus.overlay, Overlay::Switcher);
        assert_eq!(menus.handle(Action::Confirm), vec![MenuEffect::SwitchTo(2)]);
        assert_eq!(menus.overlay, Overlay::None);
        menus.open_switcher(3);
        assert_eq!(menus.handle(Action::Back), vec![MenuEffect::LeaveSwitcher]);
        assert_eq!(menus.overlay, Overlay::None);
        menus.open_switcher(0);
        assert!(menus.handle(Action::Confirm).is_empty());
    }

    #[test]
    fn add_games_opens_and_starts_looking() {
        let mut menus = Menus::new();
        menus.open_panel();
        menus.panel_focus = 2;
        assert_eq!(menus.handle(Action::Confirm), [MenuEffect::FindGames]);
        assert_eq!(menus.overlay, Overlay::AddGames);
        menus.handle(Action::Back);
        assert_eq!(menus.overlay, Overlay::Panel);
    }

    #[test]
    fn settings_adjust_with_left_and_right() {
        let mut menus = Menus::new();
        menus.open_panel();
        menus.handle(Action::Confirm); // Settings
        assert_eq!(menus.overlay, Overlay::Settings);
        assert_eq!(
            menus.handle(Action::Right),
            [MenuEffect::Adjust(Setting::SoundVolume, 1)]
        );
        menus.handle(Action::Down);
        assert_eq!(
            menus.handle(Action::Left),
            [MenuEffect::Adjust(Setting::MusicVolume, -1)]
        );
    }
}
