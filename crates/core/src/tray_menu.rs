//! Focus transitions while an app shows a menu for its tray icon.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MenuFocus {
    #[default]
    Waiting,
    App,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Foreground {
    Panel,
    Owner,
    Elsewhere,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    KeepWaiting,
    TrackOwner,
    WaitForExit,
    Clear,
    Close,
    Restore,
}

/// The main window can own a native context menu without changing foreground
/// when the menu closes. A normal activation, on the other hand, must not bury
/// the taskbar. Give the window time to enter its menu loop or get a double click.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Owner {
    Popup,
    HostedMenu,
    Pending,
    Activated,
}

pub fn owner(regular: bool, menu: bool, settled: bool, pending_click: bool) -> Owner {
    if !regular {
        Owner::Popup
    } else if menu {
        Owner::HostedMenu
    } else if !settled || pending_click {
        Owner::Pending
    } else {
        Owner::Activated
    }
}

impl MenuFocus {
    pub fn change(self, foreground: Foreground, settled: bool, owner_alive: bool) -> Action {
        match (self, foreground, settled) {
            (_, Foreground::Owner, _) => Action::TrackOwner,
            (Self::App, Foreground::Panel, _) | (_, Foreground::Panel, true) => Action::Clear,
            (Self::Waiting, _, false) => Action::KeepWaiting,
            (Self::App, Foreground::Elsewhere, false) => Action::WaitForExit,
            (Self::App, Foreground::Elsewhere, true) if !owner_alive => Action::Restore,
            (_, Foreground::Elsewhere, true) => Action::Close,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_main_window_only_covers_the_bar_while_hosting_a_menu() {
        assert_eq!(owner(true, false, false, false), Owner::Pending);
        assert_eq!(owner(true, true, true, false), Owner::HostedMenu);
        assert_eq!(owner(true, false, true, true), Owner::Pending);
        assert_eq!(owner(true, false, true, false), Owner::Activated);
        assert_eq!(owner(false, false, true, false), Owner::Popup);
    }

    #[test]
    fn panel_activation_during_a_second_click_does_not_cancel_the_handoff() {
        assert_eq!(MenuFocus::Waiting.change(Foreground::Panel, false, true), Action::KeepWaiting);
        assert_eq!(MenuFocus::Waiting.change(Foreground::Owner, false, true), Action::TrackOwner);
        assert_eq!(MenuFocus::App.change(Foreground::Panel, false, true), Action::Clear);
    }

    #[test]
    fn exit_returns_to_the_tray_but_switching_away_dismisses_it() {
        assert_eq!(MenuFocus::App.change(Foreground::Elsewhere, false, true), Action::WaitForExit);
        assert_eq!(MenuFocus::App.change(Foreground::Elsewhere, true, false), Action::Restore);
        assert_eq!(MenuFocus::App.change(Foreground::Elsewhere, true, true), Action::Close);
        assert_eq!(MenuFocus::Waiting.change(Foreground::Elsewhere, true, false), Action::Close);
    }
}
