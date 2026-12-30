//! Dissent's native desktop app. See docs/design/20-native-ui-iced.md.

pub mod app;
pub mod areas;
pub mod boot;
pub mod bridge;
pub mod desktop;
pub mod os;
pub mod store;
pub mod ui;
pub mod video;
pub mod views;

#[cfg(test)]
mod testing;

use tracing_subscriber::EnvFilter;

pub fn run() -> iced::Result {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info,mainline=error,mainline::rpc=off")))
        .init();
    install_crash_log();
    // Only the default profile takes dissent:// links and refuses a second window; dev, custom and portable
    // profiles run beside it.
    let primary = if dissent_app::profile::mode() == dissent_app::profile::Mode::Default {
        match os::instance::claim(&std::env::args().collect::<Vec<_>>()) {
            os::instance::Claim::Forwarded => return Ok(()),
            os::instance::Claim::Primary(p) => Some(p),
            os::instance::Claim::Alone => None,
        }
    } else {
        None
    };
    let boot = move || app::App::boot(primary.clone());
    let daemon = ui::fonts::ALL.into_iter().fold(iced::daemon(boot, app::App::update, app::App::view), |d, font| d.font(font));
    daemon
        .default_font(ui::fonts::SANS)
        .title(app::App::title)
        .theme(app::App::theme)
        .scale_factor(app::App::scale_factor)
        .subscription(app::App::subscription)
        .run()
}

/// The newest panics, in `crash.log` in the profile's folder: a release build has no console, so without this a crash
/// leaves nothing to go on. Each entry has the version, the time, the panicking thread, where it panicked, the first
/// 300 characters of its message and a backtrace. The file is cut back to its last half once past 256 KB.
fn install_crash_log() {
    let Ok(dir) = dissent_app::profile::data_dir(dissent_app::profile::mode()) else { return };
    let path = dir.join(CRASH_LOG);
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let message = info
            .payload()
            .downcast_ref::<&str>()
            .map(|s| s.to_string())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_default();
        let entry = format!(
            "--- v{} at {} ms since 1970, thread {:?}\n{}\n{}\n{}\n",
            env!("CARGO_PKG_VERSION"),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis()),
            std::thread::current().name().unwrap_or("unnamed"),
            info.location().map_or_else(String::new, |l| format!("at {}:{}:{}", l.file(), l.line(), l.column())),
            message.chars().take(300).collect::<String>(),
            std::backtrace::Backtrace::force_capture(),
        );
        append_capped(&path, &entry);
        default(info);
    }));
}

/// The crash log's file name, in the profile's folder.
pub const CRASH_LOG: &str = "crash.log";
const CRASH_LOG_MAX: usize = 256 * 1024;

fn append_capped(path: &std::path::Path, entry: &str) {
    let mut text = std::fs::read_to_string(path).unwrap_or_default();
    text.push_str(entry);
    if text.len() > CRASH_LOG_MAX {
        let mut cut = text.len() - CRASH_LOG_MAX / 2;
        while !text.is_char_boundary(cut) {
            cut += 1;
        }
        text.drain(..cut);
    }
    let _ = std::fs::write(path, text);
}

#[cfg(test)]
mod crash_log_tests {
    #[test]
    fn the_log_keeps_its_newest_half_once_past_its_cap() {
        let path = std::env::temp_dir().join(format!("dissent-crash-{}.log", std::process::id()));
        let _ = std::fs::remove_file(&path);
        super::append_capped(&path, "first\n");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "first\n");
        let big = "é".repeat(super::CRASH_LOG_MAX / 2);
        super::append_capped(&path, &big);
        super::append_capped(&path, "last\n");
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.len() <= super::CRASH_LOG_MAX && text.ends_with("last\n") && !text.starts_with("first"));
        let _ = std::fs::remove_file(&path);
    }
}
