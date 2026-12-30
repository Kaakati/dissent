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

/// The brand line at the top of each card (`Brand` in `gate.tsx`): the owl on a 56 px accent tile with 16 px corners,
/// and the name at 27/34 bold.
fn brand<'a, M: 'a>() -> iced::Element<'a, M> {
    use crate::ui::{fonts, style};
    use iced::widget::{container, row, text};
    row![
        container(crate::views::parts::owl(32.0, |p| p.on_accent)).center(56).style(|t: &iced::Theme| iced::widget::container::Style {
            background: Some(iced::Background::Color(crate::ui::Palette::of(t).accent)),
            border: iced::border::rounded(16),
            ..Default::default()
        }),
        text("Dissent").size(27).line_height(iced::widget::text::LineHeight::Absolute(34.into())).font(fonts::BOLD).style(style::text::strong),
    ]
    .spacing(14)
    .align_y(iced::Alignment::Center)
    .into()
}

/// A note with a mark (`Callout` in `gate.tsx`): panel fill, border, 8 px radius, 16 x 14 padding, a 16 px circle-alert
/// and 14 px text; `warn` colours both in the warning colour, otherwise the mark is accent and the text muted.
fn callout<'a, M: 'a>(icons: &crate::ui::icons::Icons, warn: bool, body: &'a str) -> iced::Element<'a, M> {
    use crate::ui::{style, tokens, Palette};
    use iced::widget::{container, row, text};
    let mark = container(icons.themed(crate::ui::icons::Icon::CircleAlert, 16.0, move |p| if warn { p.warn } else { p.accent_text }))
        .padding(iced::Padding { top: 2.0, ..iced::Padding::ZERO });
    let body = text(body)
        .size(tokens::FS_UI)
        .line_height(iced::widget::text::LineHeight::Absolute(20.into()))
        .style(move |t: &iced::Theme| {
            let p = Palette::of(t);
            iced::widget::text::Style { color: Some(if warn { p.warn } else { p.muted }) }
        })
        .width(iced::Length::Fill);
    container(row![mark, body].spacing(tokens::S3)).padding([14.0, tokens::S4]).width(iced::Length::Fill).style(style::container::card).into()
}
