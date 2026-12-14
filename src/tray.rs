use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tray_icon::menu::{Menu, MenuEvent, MenuId, MenuItem};
#[cfg(not(target_os = "linux"))]
use tray_icon::TrayIcon;
use tray_icon::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};

use crate::app_icon::generate_rgba_icon;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayAction {
    ShowWindow,
    ToggleGhost,
    LockApp,
    Quit,
}

/// Spawns a lightweight background watcher that listens for the single-instance `wake.signal` file.
/// Runs unconditionally on Windows, Linux, and macOS even if the desktop environment has no tray.
pub fn spawn_wake_watcher(ctx: egui::Context, data_dir: PathBuf) {
    let wake_signal_path = data_dir.join("wake.signal");
    std::thread::spawn(move || {
        loop {
            if wake_signal_path.exists() {
                let _ = std::fs::remove_file(&wake_signal_path);
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                ctx.request_repaint();
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    });
}

pub struct TrayController {
    #[cfg(not(target_os = "linux"))]
    _tray: TrayIcon,
    pending: Arc<Mutex<Vec<TrayAction>>>,
}

fn spawn_tray_event_pump(
    ctx: egui::Context,
    pending: Arc<Mutex<Vec<TrayAction>>>,
    id_show: MenuId,
    id_ghost: MenuId,
    id_lock: MenuId,
    id_quit: MenuId,
) {
    std::thread::spawn(move || {
        loop {
            let mut wake_show = false;
            let mut had_any = false;

            while let Ok(evt) = MenuEvent::receiver().try_recv() {
                had_any = true;
                let act = if evt.id == id_show {
                    wake_show = true;
                    Some(TrayAction::ShowWindow)
                } else if evt.id == id_ghost {
                    Some(TrayAction::ToggleGhost)
                } else if evt.id == id_lock {
                    wake_show = true;
                    Some(TrayAction::LockApp)
                } else if evt.id == id_quit {
                    wake_show = true;
                    Some(TrayAction::Quit)
                } else {
                    None
                };
                if let Some(a) = act {
                    if let Ok(mut q) = pending.lock() {
                        q.push(a);
                    }
                }
            }

            while let Ok(evt) = TrayIconEvent::receiver().try_recv() {
                let is_restore = matches!(
                    evt,
                    TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } | TrayIconEvent::DoubleClick {
                        button: MouseButton::Left,
                        ..
                    }
                );
                if is_restore {
                    had_any = true;
                    wake_show = true;
                    if let Ok(mut q) = pending.lock() {
                        q.push(TrayAction::ShowWindow);
                    }
                }
            }

            if wake_show {
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            }
            if had_any {
                ctx.request_repaint();
            }

            std::thread::sleep(Duration::from_millis(80));
        }
    });
}

impl TrayController {
    #[cfg(not(target_os = "linux"))]
    pub fn try_new(ctx: egui::Context) -> Option<Self> {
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

        let pending = Arc::new(Mutex::new(Vec::new()));
        spawn_tray_event_pump(ctx, Arc::clone(&pending), id_show, id_ghost, id_lock, id_quit);

        Some(Self {
            _tray: tray,
            pending,
        })
    }

    #[cfg(target_os = "linux")]
    pub fn try_new(ctx: egui::Context) -> Option<Self> {
        // Linux AppIndicator / tray-icon requires an active GTK event loop on the creating thread.
        let (tx, rx) = std::sync::mpsc::sync_channel::<Option<(MenuId, MenuId, MenuId, MenuId)>>(1);
        std::thread::spawn(move || {
            if gtk::init().is_err() {
                let _ = tx.send(None);
                return;
            }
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
            let Ok(icon) = tray_icon::Icon::from_rgba(rgba, 32, 32) else {
                let _ = tx.send(None);
                return;
            };
            let Ok(_tray) = TrayIconBuilder::new()
                .with_menu(Box::new(menu))
                .with_tooltip("OnRustGram — Pure Rust Telegram Client")
                .with_icon(icon)
                .build()
            else {
                let _ = tx.send(None);
                return;
            };
            let _ = tx.send(Some((id_show, id_ghost, id_lock, id_quit)));
            gtk::main();
        });

        let (id_show, id_ghost, id_lock, id_quit) =
            rx.recv_timeout(Duration::from_secs(2)).ok().flatten()?;
        let pending = Arc::new(Mutex::new(Vec::new()));
        spawn_tray_event_pump(ctx, Arc::clone(&pending), id_show, id_ghost, id_lock, id_quit);

        Some(Self { pending })
    }

    pub fn poll_actions(&self) -> Vec<TrayAction> {
        if let Ok(mut q) = self.pending.lock() {
            std::mem::take(&mut *q)
        } else {
            Vec::new()
        }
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
