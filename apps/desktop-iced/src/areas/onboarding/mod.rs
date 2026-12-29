//! Onboarding: what runs before the app proper.
//!
//! - [`gate::Gate`]: the screens for a profile that is not open yet (`boot::NotStarted`): the portable chooser, the
//!   passphrase unlock (new, copy and existing profiles), the new-device link of a portable profile, and the "already
//!   open" and failure screens. It runs before any engine exists, so it has no `Cx`: it takes the data folder
//!   explicitly and ends with [`gate::Out::Booted`] carrying the started engine. A port of
//!   `components/startup/gate.tsx`.
//! - [`first_run::State`]: the first-run identity screen (`me.first_run`): display name and picture, the recovery
//!   phrase to write down, restoring from a phrase, and linking this install as a new device of an existing identity.
//!   It runs on the area contract (`Cx`). Restoring or linking replaces the engine: [`first_run::Out::EngineRestarted`].
//!   A port of `components/startup/onboarding.tsx`.
//!
//! Wiring: `WIRING.md`.

pub mod first_run;
pub mod gate;

#[cfg(test)]
mod tests;

pub use dissent_app::profile::MIN_PASSPHRASE;

/// How strong a passphrase looks (`lib/passphrase.ts`). Only the minimum length is enforced; the rest is advice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Strength {
    Short,
    Weak,
    Fair,
    Strong,
}

impl Strength {
    pub fn of(pass: &str) -> Self {
        let len = pass.chars().count();
        if len < MIN_PASSPHRASE {
            return Self::Short;
        }
        let kinds = [
            pass.chars().any(|c| c.is_ascii_lowercase()),
            pass.chars().any(|c| c.is_ascii_uppercase()),
            pass.chars().any(|c| c.is_ascii_digit()),
            pass.chars().any(|c| !c.is_ascii_alphanumeric()),
        ]
        .into_iter()
        .filter(|k| *k)
        .count();
        if len >= 16 || (len >= 12 && kinds >= 3) {
            Self::Strong
        } else if len >= 12 || kinds >= 3 {
            Self::Fair
        } else {
            Self::Weak
        }
    }

    pub fn text(self) -> String {
        match self {
            Self::Short => format!("Use at least {MIN_PASSPHRASE} characters."),
            Self::Weak => "Weak. Add length or more kinds of character.".into(),
            Self::Fair => "Fair. A longer passphrase is safer.".into(),
            Self::Strong => "Strong passphrase.".into(),
        }
    }
}

/// The brand line at the top of each card.
fn brand<'a, M: 'a>() -> iced::Element<'a, M> {
    use crate::ui::{fonts, style};
    use iced::widget::{container, row, text};
    row![
        container(text("D").size(30).font(fonts::BOLD).color(iced::Color::WHITE))
            .width(56)
            .height(56)
            .center_x(56)
            .center_y(56)
            .style(style::container::pill_of(crate::ui::Pill::Accent)),
        text("Dissent").size(27).font(fonts::BOLD).style(style::text::strong),
    ]
    .spacing(14)
    .align_y(iced::Alignment::Center)
    .into()
}

/// A note with a mark (`Callout` in `gate.tsx`); `warn` colours it.
fn callout<'a, M: 'a>(warn: bool, body: &'a str) -> iced::Element<'a, M> {
    use crate::ui::{style, tokens};
    use iced::widget::{container, row, text};
    let mark = text("!").size(tokens::FS_UI).style(if warn { style::text::danger } else { style::text::accent });
    let body = text(body).size(tokens::FS_UI).style(if warn { style::text::danger } else { style::text::muted });
    container(row![mark, body].spacing(tokens::S3)).padding([14.0, tokens::S4]).width(iced::Length::Fill).style(style::container::card).into()
}
