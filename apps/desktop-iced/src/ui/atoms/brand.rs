//! Atom: the Dissent owl (`components/owl-mark.tsx`), drawn in the colour it is tinted with; the eyes and beak are
//! cut out.

use std::sync::LazyLock;

use iced::widget::text::{LineHeight, Text};
use iced::widget::{svg, text, Svg};
use iced::{Color, Theme};

use crate::ui::palette::Palette;

const OWL_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="140 242 973 784" fill="currentColor"><path fill-rule="evenodd" d="M626 392C560 340 470 305 380 305C300 305 255 280 230 242C218 300 225 360 248 395L203 393C212 420 225 448 240 468C180 530 140 620 140 697L170 688C156 720 156 760 158 780C160 925 380 1030 626 1026C872 1026 1092 925 1095 780C1097 760 1097 720 1085 688L1113 697C1113 620 1072 530 1014 468C1027 448 1040 420 1050 393L1005 395C1028 360 1035 300 1025 243C1000 280 950 305 870 305C780 305 690 340 626 392ZM314 657A116 116 0 1 0 546 657A116 116 0 1 0 314 657ZM708 657A116 116 0 1 0 940 657A116 116 0 1 0 708 657ZM552 754L698 754L624 878Z"/></svg>"#;

/// The owl's handle, parsed once.
static OWL: LazyLock<svg::Handle> = LazyLock::new(|| svg::Handle::from_memory(OWL_SVG));

/// The owl mark at `size` px, tinted by `color` from the palette.
pub fn owl<'a>(size: f32, color: impl Fn(&Palette) -> Color + 'a) -> Svg<'a, Theme> {
    svg(OWL.clone()).width(size).height(size).style(move |t, _| svg::Style { color: Some(color(Palette::of(t))) })
}

/// The name "Dissent" as the brand line sets it (`Brand` in `gate.tsx`): 27 px bold on 34, strong.
pub fn wordmark<'a>() -> Text<'a> {
    text("Dissent").size(27).line_height(LineHeight::Absolute(34.into())).font(crate::ui::fonts::BOLD).style(crate::ui::style::text::strong)
}
