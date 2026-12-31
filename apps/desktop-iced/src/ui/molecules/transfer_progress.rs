//! Molecule: a transfer's progress, the same everywhere a file moves (a message's card, the Transfers page, a tracker
//! file's page): the bar in the transfer's tone, then a fixed-width percentage and the status line ("4.2 MB of 9.8 MB
//! · 1.1 MB/s · about 5 s left", "Stalled: no data for 20 s", "Paused"). The percentage sits in a box wide enough for
//! "100%", so the words after it do not move as the number changes.

use iced::widget::text::Wrapping;
use iced::widget::{column, container, row};
use iced::{Alignment, Element, Length};

use crate::ui::atoms::{label, progress_transfer, BarTone, Scale, Tone, Typeset, Weight};

/// The percentage's box: "100%" at 12 px semibold, with a little air.
const PERCENT_W: f32 = 36.0;

/// The status line's colour for a bar tone: muted while it moves or rests, the tone's colour otherwise.
fn tone_of(bar: BarTone) -> Tone {
    match bar {
        BarTone::Active | BarTone::Quiet => Tone::Muted,
        BarTone::Warn => Tone::Warn,
        BarTone::Danger => Tone::Danger,
        BarTone::Success => Tone::Success,
    }
}

/// The bar (when `bar` is set: the transfer has started and is not over) over the status line. `percent` may be
/// empty, and the box then goes too.
pub fn transfer_progress<'a, M: 'a>(value: Option<f32>, tone: BarTone, percent: &str, detail: &str) -> Element<'a, M> {
    let mut status = row![].spacing(6).align_y(Alignment::Center);
    if !percent.is_empty() {
        status = status.push(container(label(percent.to_owned(), Scale::Caption).weight(Weight::Semibold).tone(Tone::Strong).wrapping(Wrapping::None)).width(PERCENT_W));
    }
    status = status.push(label(detail.to_owned(), Scale::Caption).tone(tone_of(tone)).width(Length::Fill));
    match value {
        Some(v) => column![progress_transfer(v, tone), status].spacing(6).width(Length::Fill).into(),
        None => status.width(Length::Fill).into(),
    }
}
