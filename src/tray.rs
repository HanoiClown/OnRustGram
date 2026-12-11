use tray_icon::menu::{Menu, MenuEvent, MenuId, MenuItem};
use tray_icon::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

use crate::app_icon::generate_rgba_icon;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayAction {
    ShowWindow,
    ToggleGhost,
    LockApp,
    Quit,
}

pub struct TrayController {
    _tray: TrayIcon,
    id_show: MenuId,
    id_ghost: MenuId,
    id_lock: MenuId,
    id_quit: MenuId,
}

impl TrayController {
    pub fn try_new() -> Option<Self> {
        let menu = Menu::new();
        let item_show = MenuItem::new("Show OnRustGram", true, None);
        let item_ghost = MenuItem::new("Toggle Ghost Mode", true, None);
        let item_lock = MenuItem::new("Lock OnRustGram", true, None);
        let item_quit = MenuItem::new("Quit OnRustGram", true, None);

        let id_show = item_show.id().clone();
        let id_ghost = item_ghost.id().clone();
        let id_lock = item_lock.id().clone();
        let id_quit = item_quit.id().clone();

        let _ = menu.append(&item_show);
        let _ = menu.append(&item_ghost);
        let _ = menu.append(&item_lock);
        let _ = menu.append(&item_quit);

        let rgba = generate_rgba_icon(32);
        let icon = tray_icon::Icon::from_rgba(rgba, 32, 32).ok()?;
        let tray = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip("OnRustGram — Pure Rust Telegram Client")
            .with_icon(icon)
            .build()
            .ok()?;

        Some(Self {
            _tray: tray,
            id_show,
            id_ghost,
            id_lock,
            id_quit,
        })
    }

    pub fn poll_actions(&self) -> Vec<TrayAction> {
        let mut actions = Vec::new();
        while let Ok(evt) = MenuEvent::receiver().try_recv() {
            if evt.id == self.id_show {
                actions.push(TrayAction::ShowWindow);
            } else if evt.id == self.id_ghost {
                actions.push(TrayAction::ToggleGhost);
            } else if evt.id == self.id_lock {
                actions.push(TrayAction::LockApp);
            } else if evt.id == self.id_quit {
                actions.push(TrayAction::Quit);
            }
        }
        while let Ok(evt) = TrayIconEvent::receiver().try_recv() {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = evt
            {
                actions.push(TrayAction::ShowWindow);
            }
        }
        actions
    }
}

/// Dispatches a non-blocking native OS desktop toast notification.
pub fn send_desktop_notification(title: String, body: String) {
    std::thread::spawn(move || {
        let _ = notify_rust::Notification::new()
            .summary(&title)
            .body(&body)
            .appname("OnRustGram")
            .show();
    });
}
