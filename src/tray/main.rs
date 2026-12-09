//! KDE / Hyprland StatusNotifierItem bar icon + background Wayland clipboard watcher.
mod model;

use std::time::Duration;

use maprisma_clipboard::clipboard;
use maprisma_clipboard::i18n::{self, choices};
use maprisma_clipboard::store::{ClipKind, ClipboardStore};
use maprisma_clipboard::{APP_NAME, ICON, ICON_PAUSED, TRAY_BUS, WINDOW_BUS, data_dir, load_prefs};
use maprisma_kit_tray::{Event, Kind, Look, MenuItem, Tray, window::AppWindow};
use model::Action;
use tokio::sync::mpsc;

/// The app's menu (with its actions) as the shared tray shows it.
fn menu_of(item: &model::Item) -> MenuItem {
    MenuItem::item(item.id, item.label.clone())
        .enabled(item.enabled)
        .kind(if item.separator { Kind::Separator } else { Kind::Normal })
        .children(item.children.iter().map(menu_of).collect())
}

fn icon_name(paused: bool) -> &'static str {
    if paused { ICON_PAUSED } else { ICON }
}

/// The tray for this history size, pause state and menu. The attention icon and the tooltip's
/// icon follow the icon (paused or recording).
fn look(count: usize, paused: bool, menu: &model::Item) -> Look {
    Look {
        id: "maprisma-clipboard".into(),
        title: APP_NAME.into(),
        icon_name: icon_name(paused).into(),
        attention_icon_name: icon_name(paused).into(),
        tooltip_title: APP_NAME.into(),
        tooltip_body: model::tooltip(count, paused),
        menu: menu_of(menu),
        ..Default::default()
    }
}

/// What a tray event does: left and middle click toggle the window, the menu runs the entry
/// of the menu shown now.
fn action_of(event: Event, menu: &model::Item) -> Option<Action> {
    match event {
        Event::Activate { .. } | Event::SecondaryActivate { .. } => Some(Action::Activate),
        Event::Menu(id) => menu.activate(id),
        _ => None, // scroll, menu opened/closed: nothing (as before)
    }
}

/// Reads history and settings again (off the runtime thread) and shows them; returns the
/// app's menu now shown, whose entries the next clicks run.
async fn refresh_state(tray: &Tray, dir: &std::path::Path, lang_error: bool) -> model::Item {
    let d = dir.to_path_buf();
    let (store, paused) = tokio::task::spawn_blocking(move || {
        i18n::reload_prefs();
        let prefs = load_prefs();
        let store = ClipboardStore::load_from(&d);
        (store, prefs.paused)
    })
    .await
    .unwrap_or_default();
    let menu = model::menu(&store.items, paused, lang_error);
    let new = look(store.items.len(), paused, &menu);
    let _ = tray.update(|l| *l = new).await;
    menu
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dir = data_dir();
    let prefs = load_prefs();
    let store = ClipboardStore::load_or_migrate(&dir, prefs.max_items);
    let mut menu = model::menu(&store.items, prefs.paused, false);

    // Single tray instance per session.
    let Some((tray, mut events)) =
        maprisma_kit_tray::start(TRAY_BUS, look(store.items.len(), prefs.paused, &menu)).await?
    else {
        return Ok(());
    };
    let window = AppWindow::sibling(WINDOW_BUS, "/Window", WINDOW_BUS, "maprisma-clipboard", &["--window"]);

    // Continuous Wayland clipboard watcher
    let (clip_tx, mut clip_rx) = mpsc::unbounded_channel();
    tokio::spawn(clipboard::run_watcher(dir.clone(), clip_tx));

    // Watch external edits to history.json / config.json (e.g. from the UI window)
    let mut poll_tick = tokio::time::interval(Duration::from_secs(1));
    let mut last_hist_mtime = ClipboardStore::history_mtime(&dir);
    let mut last_cfg_mtime = std::fs::metadata(i18n::config_path()).ok().and_then(|m| m.modified().ok());

    loop {
        tokio::select! {
            Some(()) = clip_rx.recv() => {
                while clip_rx.try_recv().is_ok() {}
                last_hist_mtime = ClipboardStore::history_mtime(&dir);
                menu = refresh_state(&tray, &dir, false).await;
            }
            _ = poll_tick.tick() => {
                let hist_m = ClipboardStore::history_mtime(&dir);
                let cfg_m = std::fs::metadata(i18n::config_path()).ok().and_then(|m| m.modified().ok());
                if hist_m != last_hist_mtime || cfg_m != last_cfg_mtime {
                    last_hist_mtime = hist_m;
                    last_cfg_mtime = cfg_m;
                    menu = refresh_state(&tray, &dir, false).await;
                }
            }
            Some(event) = events.recv() => {
                let Some(action) = action_of(event, &menu) else { continue };
                match action {
                    Action::Quit => return Ok(()),
                    Action::Open => window.open(tray.connection()).await,
                    Action::Activate => window.toggle(tray.connection()).await,
                    Action::TogglePause => {
                        let next = !load_prefs().paused;
                        let _ = i18n::write_pref("paused", Some(next.into()));
                        menu = refresh_state(&tray, &dir, false).await;
                    }
                    Action::CopyClip(id) => {
                        let d = dir.clone();
                        let _ = tokio::task::spawn_blocking(move || {
                            let store = ClipboardStore::load_from(&d);
                            if let Some(entry) = store.items.iter().find(|e| e.id == id) {
                                match &entry.kind {
                                    ClipKind::Image { .. } => {
                                        if let Some(path) = entry.image_path(&d) {
                                            let _ = clipboard::copy_image(&path);
                                        }
                                    }
                                    _ => {
                                        let _ = clipboard::copy_text(&entry.text);
                                    }
                                }
                            }
                        }).await;
                    }
                    Action::ClearUnpinned => {
                        let d = dir.clone();
                        let _ = tokio::task::spawn_blocking(move || {
                            let mut store = ClipboardStore::load_from(&d);
                            store.clear_unpinned(Some(&d));
                            let _ = store.save_to(&d);
                        }).await;
                        menu = refresh_state(&tray, &dir, false).await;
                    }
                    Action::Language(idx) => {
                        let list = choices();
                        let mut err = false;
                        if let Some((code, _)) = list.get(idx) {
                            err = i18n::save(code).is_err();
                        }
                        menu = refresh_state(&tray, &dir, err).await;
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shared_menu_mirrors_the_apps() {
        let ours = model::menu(&[], false, true);
        let shown = menu_of(&ours);
        assert_eq!(shown.children.len(), ours.children.len());
        for (a, b) in shown.children.iter().zip(&ours.children) {
            assert_eq!((a.id, &a.label, a.enabled), (b.id, &b.label, b.enabled));
            assert_eq!(a.kind == Kind::Separator, b.separator);
            assert_eq!(a.children.len(), b.children.len());
        }
        // Clicks map back to the app's actions; info lines and separators do nothing.
        assert_eq!(action_of(Event::Menu(1), &ours), Some(Action::Open));
        assert_eq!(action_of(Event::Menu(2), &ours), Some(Action::TogglePause));
        assert_eq!(action_of(Event::Menu(31), &ours), Some(Action::ClearUnpinned));
        assert_eq!(action_of(Event::Menu(100), &ours), Some(Action::Language(0)));
        assert_eq!(action_of(Event::Menu(51), &ours), Some(Action::Quit));
        assert_eq!(action_of(Event::Menu(20), &ours), None);
        assert_eq!(action_of(Event::Menu(49), &ours), None);
        assert_eq!(action_of(Event::Menu(3), &ours), None);
        assert_eq!(action_of(Event::Menu(999), &ours), None);
        assert_eq!(action_of(Event::Activate { x: 0, y: 0 }, &ours), Some(Action::Activate));
        assert_eq!(action_of(Event::SecondaryActivate { x: 0, y: 0 }, &ours), Some(Action::Activate));
    }

    #[test]
    fn the_look_follows_pause() {
        let l = look(0, false, &model::menu(&[], false, false));
        assert_eq!(
            (l.id.as_str(), l.title.as_str(), l.icon_name.as_str(), l.attention_icon_name.as_str(), l.tooltip_icon.as_str(), l.tooltip_title.as_str()),
            ("maprisma-clipboard", APP_NAME, ICON, ICON, "", APP_NAME)
        );
        assert_eq!(l.tooltip_body, model::tooltip(0, false));
        assert_eq!(l.status, maprisma_kit_tray::Status::Active);
        // Paused: icon, attention icon and (through the icon) the tooltip's icon change.
        let p = look(3, true, &model::menu(&[], true, false));
        assert_eq!((p.icon_name.as_str(), p.attention_icon_name.as_str()), (ICON_PAUSED, ICON_PAUSED));
        assert_eq!(p.tooltip_body, model::tooltip(3, true));
    }
}
