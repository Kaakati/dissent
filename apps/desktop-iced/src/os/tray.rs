//! The tray icon and its menu, as the Tauri app had them: Open Dissent, a Status submenu (Online, Idle, Do Not
//! Disturb, Invisible), Mute notifications and Quit Dissent. A left click opens the window (Windows and macOS; Linux
//! trays open the menu on any click). The glyph follows the system theme: white on a dark taskbar, #1e1f22 on a light
//! one, and a template image on macOS so the menu bar tints it.
//!
//! Windows and macOS keep the icon on the main thread, where the event loop delivers its messages, so [`Tray::install`]
//! must run from `update` (on macOS, the app must have finished launching). Linux trays are GTK: the icon lives on a
//! thread of its own running GTK's loop, and [`Tray`] sends it the check-mark and glyph changes.
//!
//! Clicks and menu choices come back through [`events`] as [`TrayAction`]s. The app applies them through the same paths
//! as the settings page (status through the engine, muting through `Services::apply_shell`) and then moves the check
//! marks with [`Tray::sync_status`] and [`Tray::sync_mute`].

use dissent_app::shell_settings::ShellSettings;
use dissent_core::Status;
use iced::theme::Mode;
use iced::Subscription;
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

use super::inbox::forward;

const TRAY_ID: &str = "main";
/// White glyph, for dark themes.
const LIGHT_GLYPH: &[u8] = include_bytes!("icons/tray@2x.png");
/// #1e1f22 glyph, for light themes.
const DARK_GLYPH: &[u8] = include_bytes!("icons/tray-dark@2x.png");

/// The Status submenu, in order: menu id, label and the status it sets.
const STATUSES: [(&str, &str, Status); 4] = [
    ("status:online", "Online", Status::Online),
    ("status:idle", "Idle", Status::Idle),
    ("status:dnd", "Do Not Disturb", Status::Dnd),
    ("status:invisible", "Invisible", Status::Invisible),
];

/// What the user chose in the tray.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayAction {
    /// Show, restore and focus the main window ([`super::show_window`]).
    Open,
    /// Shut the engine down, then exit.
    Quit,
    /// Turn notification muting to the opposite of the saved setting, then [`Tray::sync_mute`].
    ToggleMute,
    /// Set our status through the engine. Its `StatusChanged` event then moves the check mark ([`Tray::sync_status`]).
    SetStatus(Status),
}

/// What closing the main window does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CloseAction {
    /// Hide the window and keep running in the tray. `notice`: this is the first time, so mark the notice shown
    /// (`ShellState::mark_tray_notice_shown`) and show `Notifier::tray_notice`.
    Hide { notice: bool },
    /// Shut the engine down, then exit.
    Quit,
}

/// The answer to a close request on the main window (open it with `exit_on_close_request: false` and subscribe to
/// `window::close_requests()`): hide to the tray while "keep running" is on, otherwise quit.
pub fn close_action(settings: &ShellSettings) -> CloseAction {
    if settings.keep_running {
        CloseAction::Hide { notice: !settings.tray_notice_shown }
    } else {
        CloseAction::Quit
    }
}

/// The tray's clicks and menu choices. Keep it subscribed while the [`Tray`] exists.
pub fn events() -> Subscription<TrayAction> {
    Subscription::batch([
        Subscription::run(|| {
            forward("tray-icon-events", 16, || loop {
                let event = TrayIconEvent::receiver().recv().ok()?;
                if let Some(action) = click_action(&event) {
                    return Some(action);
                }
            })
        }),
        Subscription::run(|| {
            forward("tray-menu-events", 16, || loop {
                let event = MenuEvent::receiver().recv().ok()?;
                if let Some(action) = menu_action(event.id().as_ref()) {
                    return Some(action);
                }
            })
        }),
    ])
}

fn click_action(event: &TrayIconEvent) -> Option<TrayAction> {
    matches!(event, TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. })
        .then_some(TrayAction::Open)
}

fn menu_action(id: &str) -> Option<TrayAction> {
    match id {
        "open" => Some(TrayAction::Open),
        "quit" => Some(TrayAction::Quit),
        "mute" => Some(TrayAction::ToggleMute),
        other => STATUSES.iter().find(|(sid, _, _)| *sid == other).map(|(_, _, status)| TrayAction::SetStatus(*status)),
    }
}

/// The glyph for a system theme. Light taskbars get the dark glyph.
fn glyph_for(mode: Mode) -> &'static [u8] {
    match mode {
        Mode::Light => DARK_GLYPH,
        _ => LIGHT_GLYPH,
    }
}

/// What the tray shows when it is made.
#[derive(Clone, Copy, Debug)]
pub struct TrayState {
    pub status: Status,
    pub muted: bool,
    /// The system theme (`iced::system::theme()`), for the glyph.
    pub theme: Mode,
}

enum Change {
    Status(Status),
    Mute(bool),
    Theme(Mode),
}

/// The tray icon. Dropping it removes the icon.
pub struct Tray {
    #[cfg(not(target_os = "linux"))]
    items: Items,
    #[cfg(target_os = "linux")]
    tx: iced::futures::channel::mpsc::UnboundedSender<Change>,
}

impl Tray {
    /// Puts the icon in the tray. Main thread, from `update`, once the event loop runs.
    #[cfg(not(target_os = "linux"))]
    pub fn install(state: TrayState) -> Result<Tray, String> {
        Ok(Tray { items: Items::build(state)? })
    }

    /// Puts the icon in the tray, on a GTK thread of its own. A failure there (no GTK display, no indicator support) is
    /// logged and leaves the app without a tray.
    #[cfg(target_os = "linux")]
    pub fn install(state: TrayState) -> Result<Tray, String> {
        use iced::futures::StreamExt;
        let (tx, mut rx) = iced::futures::channel::mpsc::unbounded::<Change>();
        std::thread::Builder::new()
            .name("tray-gtk".into())
            .spawn(move || {
                if let Err(e) = gtk::init() {
                    tracing::warn!(error = %e, "no tray: GTK could not start");
                    return;
                }
                let context = gtk::glib::MainContext::default();
                let Ok(_owner) = context.acquire() else {
                    tracing::warn!("no tray: GTK's main context is taken");
                    return;
                };
                let items = match Items::build(state) {
                    Ok(items) => items,
                    Err(e) => {
                        tracing::warn!(error = %e, "no tray");
                        return;
                    }
                };
                // Ends GTK's loop, and with it the icon, when the Tray is dropped.
                context.spawn_local(async move {
                    while let Some(change) = rx.next().await {
                        items.apply(change);
                    }
                    gtk::main_quit();
                });
                gtk::main();
            })
            .map_err(|e| e.to_string())?;
        Ok(Tray { tx })
    }

    /// Moves the Status check mark to `status`. Call it on the engine's `StatusChanged`.
    pub fn sync_status(&self, status: Status) {
        self.send(Change::Status(status));
    }

    /// Sets the Mute notifications check mark. Call it after every change of the setting, from the tray or the page.
    pub fn sync_mute(&self, muted: bool) {
        self.send(Change::Mute(muted));
    }

    /// Switches the glyph for the system theme. Call it on `iced::system::theme_changes()`.
    pub fn set_theme(&self, mode: Mode) {
        self.send(Change::Theme(mode));
    }

    fn send(&self, change: Change) {
        #[cfg(not(target_os = "linux"))]
        self.items.apply(change);
        #[cfg(target_os = "linux")]
        let _ = self.tx.unbounded_send(change);
    }
}

/// The icon and the menu items whose check marks change. They live on the thread that made them.
struct Items {
    icon: TrayIcon,
    statuses: Vec<(Status, CheckMenuItem)>,
    mute: CheckMenuItem,
}

impl Items {
    fn build(state: TrayState) -> Result<Items, String> {
        let err = |e: &dyn std::fmt::Display| e.to_string();
        let open = MenuItem::with_id("open", "Open Dissent", true, None);
        let status_menu = Submenu::with_id("status", "Status", true);
        let mut statuses = Vec::new();
        for (id, label, value) in STATUSES {
            let item = CheckMenuItem::with_id(id, label, true, value == state.status, None);
            status_menu.append(&item).map_err(|e| err(&e))?;
            statuses.push((value, item));
        }
        let mute = CheckMenuItem::with_id("mute", "Mute notifications", true, state.muted, None);
        let quit = MenuItem::with_id("quit", "Quit Dissent", true, None);
        let (sep_a, sep_b) = (PredefinedMenuItem::separator(), PredefinedMenuItem::separator());
        let menu = Menu::with_items(&[&open, &status_menu, &sep_a, &mute, &sep_b, &quit]).map_err(|e| err(&e))?;
        let icon = TrayIconBuilder::new()
            .with_id(TRAY_ID)
            .with_icon(glyph(state.theme)?)
            .with_icon_as_template(cfg!(target_os = "macos"))
            .with_tooltip(super::PRODUCT)
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .build()
            .map_err(|e| err(&e))?;
        Ok(Items { icon, statuses, mute })
    }

    fn apply(&self, change: Change) {
        match change {
            Change::Status(status) => {
                for (value, item) in &self.statuses {
                    item.set_checked(*value == status);
                }
            }
            Change::Mute(muted) => self.mute.set_checked(muted),
            Change::Theme(mode) => {
                let set = glyph(mode).and_then(|g| {
                    self.icon.set_icon_with_as_template(Some(g), cfg!(target_os = "macos")).map_err(|e| e.to_string())
                });
                if let Err(e) = set {
                    tracing::warn!(error = %e, "could not switch the tray glyph");
                }
            }
        }
    }
}

fn glyph(mode: Mode) -> Result<Icon, String> {
    let image = image::load_from_memory_with_format(glyph_for(mode), image::ImageFormat::Png).map_err(|e| e.to_string())?;
    let rgba = image.into_rgba8();
    let (w, h) = rgba.dimensions();
    Icon::from_rgba(rgba.into_raw(), w, h).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_ids_map_to_the_tauri_trays_actions() {
        assert_eq!(menu_action("open"), Some(TrayAction::Open));
        assert_eq!(menu_action("quit"), Some(TrayAction::Quit));
        assert_eq!(menu_action("mute"), Some(TrayAction::ToggleMute));
        assert_eq!(menu_action("status:dnd"), Some(TrayAction::SetStatus(Status::Dnd)));
        assert_eq!(menu_action("status:invisible"), Some(TrayAction::SetStatus(Status::Invisible)));
        assert_eq!(menu_action("status"), None, "the submenu itself does nothing");
        assert_eq!(menu_action("other"), None);
    }

    #[test]
    fn closing_hides_to_the_tray_only_while_keep_running_is_on() {
        let off = ShellSettings::default();
        assert_eq!(close_action(&off), CloseAction::Quit);
        let first = ShellSettings { keep_running: true, ..off };
        assert_eq!(close_action(&first), CloseAction::Hide { notice: true });
        let later = ShellSettings { keep_running: true, tray_notice_shown: true, ..off };
        assert_eq!(close_action(&later), CloseAction::Hide { notice: false });
    }

    #[test]
    fn light_taskbars_get_the_dark_glyph_and_both_glyphs_decode() {
        assert_eq!(glyph_for(Mode::Light), DARK_GLYPH);
        assert_eq!(glyph_for(Mode::Dark), LIGHT_GLYPH);
        assert_eq!(glyph_for(Mode::None), LIGHT_GLYPH, "an unknown theme is treated as dark, as the Tauri app did");
        for bytes in [LIGHT_GLYPH, DARK_GLYPH] {
            let image = image::load_from_memory_with_format(bytes, image::ImageFormat::Png).unwrap();
            assert_eq!((image.width(), image.height()), (64, 64));
        }
    }

    #[test]
    fn only_a_left_click_release_opens_the_window() {
        let click = |button, button_state| TrayIconEvent::Click {
            id: TRAY_ID.into(),
            position: Default::default(),
            rect: Default::default(),
            button,
            button_state,
        };
        assert_eq!(click_action(&click(MouseButton::Left, MouseButtonState::Up)), Some(TrayAction::Open));
        assert_eq!(click_action(&click(MouseButton::Left, MouseButtonState::Down)), None);
        assert_eq!(click_action(&click(MouseButton::Right, MouseButtonState::Up)), None);
    }
}
