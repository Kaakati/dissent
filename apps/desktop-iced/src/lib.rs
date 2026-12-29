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
