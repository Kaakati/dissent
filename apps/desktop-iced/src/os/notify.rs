//! Desktop notifications, as tauri-plugin-notification showed them: through `notify-rust`, which is WinRT toasts on
//! Windows, the notification center on macOS and the freedesktop D-Bus service on Linux.
//!
//! - Windows: toasts carry the app id `chat.dissent.desktop` (the AUMID the installer's Start menu shortcut sets) except
//!   from a cargo `target/` folder, where they are PowerShell's. The same id clears them from the Action Center.
//!   Windows reports a click only while the toast is on screen, as before.
//! - macOS: notifications are sent as `chat.dissent.desktop` (Terminal's in a dev build). They cannot be withdrawn.
//! - Linux: a click is the notification's `default` action. Shown notifications are closed by [`Notifier::clear_delivered`].
//!
//! Each notification waits for its click on a thread of its own, which ends when the notification is clicked or goes
//! away. Whether to notify at all (window in the background, muted, Do Not Disturb, one per conversation per few
//! seconds) is the app's rule, not this module's.

use iced::Subscription;

use super::Inbox;

/// Clicks waiting for the app. More are dropped.
const QUEUE: usize = 16;
/// Linux: the most notifications kept for closing later. Older ones are forgotten (the server still expires them).
#[cfg(all(unix, not(target_os = "macos")))]
const TRACKED: usize = 32;

/// A notification to show.
#[derive(Clone, Debug, Default)]
pub struct Toast {
    pub title: String,
    pub body: String,
    /// The conversation key it is for (`dm:<peer>`, `group:<id>`, `ch:<community>:<channel>`, a reminder's key), given
    /// back on click. `None` for one with nothing to open, such as the tray notice.
    pub conv: Option<String>,
}

/// A notification was clicked: bring the window forward and open `conv`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Click {
    pub conv: String,
}

/// Shows notifications and reports their clicks. One per app.
#[derive(Clone)]
pub struct Notifier {
    clicks: Inbox<Click>,
    #[cfg(all(unix, not(target_os = "macos")))]
    shown: std::sync::Arc<std::sync::Mutex<Vec<std::sync::Arc<notify_rust::NotificationHandle>>>>,
}

impl Default for Notifier {
    fn default() -> Self {
        Self::new()
    }
}

impl Notifier {
    pub fn new() -> Self {
        #[cfg(target_os = "macos")]
        {
            let id = if cfg!(debug_assertions) { "com.apple.Terminal" } else { dissent_app::profile::IDENTIFIER };
            let _ = notify_rust::set_application(id);
        }
        Self {
            clicks: Inbox::new(QUEUE),
            #[cfg(all(unix, not(target_os = "macos")))]
            shown: Default::default(),
        }
    }

    /// Clicks on notifications that carried a conversation. Keep it subscribed for the life of the app.
    pub fn clicks(&self) -> Subscription<Click> {
        self.clicks.subscription()
    }

    /// Shows `toast` without blocking: the OS call and the wait for its click run on a thread of their own.
    pub fn show(&self, toast: Toast) {
        let notification = build(&toast);
        let this = self.clone();
        let spawned = std::thread::Builder::new()
            .name("notification".into())
            .spawn(move || this.wait(notification, toast.conv));
        if let Err(e) = spawned {
            tracing::warn!(error = %e, "could not show a notification");
        }
    }

    /// The one-time "still running in the tray" notice after the first close to the tray.
    pub fn tray_notice(&self) {
        self.show(Toast { title: super::PRODUCT.into(), body: "Dissent is still running in the tray".into(), conv: None });
    }

    fn clicked(&self, conv: Option<String>) {
        if let Some(conv) = conv {
            self.clicks.push(Click { conv });
        }
    }

    #[cfg(any(windows, target_os = "macos"))]
    fn wait(&self, notification: notify_rust::Notification, conv: Option<String>) {
        let handle = match notification.show() {
            Ok(handle) => handle,
            Err(e) => {
                tracing::warn!(error = %e, "could not show a notification");
                return;
            }
        };
        let _ = handle.wait_for_response(|response: &notify_rust::NotificationResponse| {
            if matches!(response, notify_rust::NotificationResponse::Default) {
                self.clicked(conv.clone());
            }
        });
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    fn wait(&self, notification: notify_rust::Notification, conv: Option<String>) {
        use std::sync::Arc;
        let handle = match futures_lite::future::block_on(notification.show_async()) {
            Ok(handle) => Arc::new(handle),
            Err(e) => {
                tracing::warn!(error = %e, "could not show a notification");
                return;
            }
        };
        {
            let mut shown = self.shown.lock().unwrap_or_else(|e| e.into_inner());
            if shown.len() >= TRACKED {
                shown.remove(0);
            }
            shown.push(handle.clone());
        }
        futures_lite::future::block_on(handle.wait_for_action_async(|response| {
            let default = match response {
                notify_rust::NotificationResponse::Default => true,
                notify_rust::NotificationResponse::Action(action) => action == "default",
                _ => false,
            };
            if default {
                self.clicked(conv.clone());
            }
        }));
        let mut shown = self.shown.lock().unwrap_or_else(|e| e.into_inner());
        shown.retain(|h| !Arc::ptr_eq(h, &handle));
    }

    /// The user is in the app: the message notifications it delivered are withdrawn. Windows clears this app's toasts
    /// from the Action Center (not from a cargo build folder, where they are not this app's); Linux closes the ones
    /// still shown; macOS cannot withdraw them. Runs off the UI thread. Pair it with [`super::stop_attention`].
    pub fn clear_delivered(&self) {
        #[cfg(windows)]
        {
            if !toasts_are_ours() {
                return;
            }
            let spawned = std::thread::Builder::new().name("clear-notifications".into()).spawn(|| {
                use windows::UI::Notifications::ToastNotificationManager;
                let id = windows::core::HSTRING::from(dissent_app::profile::IDENTIFIER);
                if let Err(e) = ToastNotificationManager::History().and_then(|h| h.ClearWithId(&id)) {
                    tracing::debug!(error = %e, "delivered notifications could not be cleared");
                }
            });
            if let Err(e) = spawned {
                tracing::debug!(error = %e, "delivered notifications could not be cleared");
            }
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            let shown = std::mem::take(&mut *self.shown.lock().unwrap_or_else(|e| e.into_inner()));
            if shown.is_empty() {
                return;
            }
            let spawned = std::thread::Builder::new().name("clear-notifications".into()).spawn(move || {
                for handle in shown {
                    futures_lite::future::block_on(handle.close_async());
                }
            });
            if let Err(e) = spawned {
                tracing::debug!(error = %e, "delivered notifications could not be closed");
            }
        }
    }
}

/// Whether toasts carry this app's id: not from a cargo build folder, as tauri-plugin-notification decided.
#[cfg(windows)]
fn toasts_are_ours() -> bool {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| !dissent_app::badge::in_build_dir(dir)))
        .unwrap_or(false)
}

fn build(toast: &Toast) -> notify_rust::Notification {
    let mut n = notify_rust::Notification::new();
    n.summary(if toast.title.is_empty() { super::PRODUCT } else { &toast.title });
    n.body(&toast.body);
    n.auto_icon();
    #[cfg(windows)]
    if toasts_are_ours() {
        n.app_id(dissent_app::profile::IDENTIFIER);
    }
    // The freedesktop spec reports a click on the notification itself only for one that offers `default`.
    #[cfg(all(unix, not(target_os = "macos")))]
    n.action("default", "");
    n
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_click_reaches_the_app_only_for_a_notification_with_a_conversation() {
        let notifier = Notifier::new();
        notifier.clicked(None);
        notifier.clicked(Some("dm:abc".into()));
        assert_eq!(notifier.clicks.next_blocking(), Some(Click { conv: "dm:abc".into() }));
    }

    #[test]
    fn an_empty_title_falls_back_to_the_product_name() {
        let n = build(&Toast { title: String::new(), body: "hi".into(), conv: None });
        assert_eq!(n.summary, "Dissent");
        assert_eq!(n.body, "hi");
    }
}
