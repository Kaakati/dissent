//! Molecule: a form field: its small-caps label over the control, and an optional hint or error under it.

use iced::widget::column;
use iced::Element;

use crate::ui::atoms::{muted, overline, overline_compact};
use crate::ui::style;
use crate::ui::tokens::S1;

/// What shows under the control.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Help<'a> {
    None,
    Hint(&'a str),
    Error(&'a str),
}

pub fn form_field<'a, M: 'a>(label: &str, control: impl Into<Element<'a, M>>, help: Help<'a>) -> Element<'a, M> {
    let mut c = column![overline(label), control.into()].spacing(S1);
    match help {
        Help::None => {}
        Help::Hint(h) => c = c.push(muted(h)),
        Help::Error(e) => c = c.push(muted(e).style(style::text::danger)),
    }
    c.into()
}

/// A field with an [`overline_compact`] label and no help line (the files pages' forms).
pub fn form_field_compact<'a, M: 'a>(label: &str, control: impl Into<Element<'a, M>>) -> Element<'a, M> {
    column![overline_compact(label), control.into()].spacing(S1).into()
}
