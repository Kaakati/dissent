//! Atoms: the text field (`components/ui/input.tsx`) and the text box (`textarea.tsx`).

use iced::widget::text::LineHeight;
use iced::advanced::text::highlighter::PlainText;
use iced::widget::{text_editor, text_input, TextEditor, TextInput};

use crate::ui::style;
use crate::ui::tokens::{FS_BODY, FS_UI, S3};

/// A form field: 40 px high, 12 px sides, 14 px text. Add `.on_input`, `.on_submit`, `.id` as needed.
pub fn input<'a, M: Clone + 'a>(placeholder: &str, value: &str) -> TextInput<'a, M> {
    text_input(placeholder, value).size(FS_UI).line_height(LineHeight::Absolute(20.into())).padding([10.0, S3]).style(style::input::default)
}

/// [`input`] in the monospace face at 11 px on the same 20 px line (a code to copy, like a device-link code).
pub fn input_mono<'a, M: Clone + 'a>(placeholder: &str, value: &str) -> TextInput<'a, M> {
    input(placeholder, value).font(crate::ui::fonts::MONO).size(crate::ui::tokens::FS_META)
}

/// [`input_mono`] read-only, not disabled (`<Input readOnly>`): a link to copy that reads at full strength (an
/// invite or contact link). Give it no `.on_input`.
pub fn input_read_only<'a, M: Clone + 'a>(placeholder: &str, value: &str) -> TextInput<'a, M> {
    input_mono(placeholder, value).style(style::input::read_only)
}

/// [`input`] in the monospace face at its own 14 px on 20 (a code the user types in, like a recovery code).
pub fn input_code<'a, M: Clone + 'a>(placeholder: &str, value: &str) -> TextInput<'a, M> {
    input(placeholder, value).font(crate::ui::fonts::MONO)
}

/// [`input`] at 16 px on the font's own line height (1.3) (the quick switcher's and the files search's field); set
/// the padding on the result.
pub fn input_lg<'a, M: Clone + 'a>(placeholder: &str, value: &str) -> TextInput<'a, M> {
    input(placeholder, value).size(FS_BODY).line_height(LineHeight::default())
}

/// A field drawn as the line it edits (the first-run name): 17 px semibold on 24, no frame and no padding.
pub fn input_inline<'a, M: Clone + 'a>(placeholder: &str, value: &str) -> TextInput<'a, M> {
    input(placeholder, value).size(17).line_height(LineHeight::Absolute(24.into())).font(crate::ui::fonts::SEMIBOLD).padding([0.0, 0.0]).style(style::input::bare)
}

/// [`input`] on a profile card: in the card's own colours when `themed` (a profile with its owner's theme), else the
/// plain field (the profile dialog's note).
pub fn input_themed<'a, M: Clone + 'a>(placeholder: &str, value: &str, themed: bool) -> TextInput<'a, M> {
    input(placeholder, value).style(if themed { style::input::profile_theme } else { style::input::default })
}

/// The settings window's search field: 13 px on a 40 px line, 12 px sides, on the rail fill.
pub fn input_settings_search<'a, M: Clone + 'a>(placeholder: &str, value: &str) -> TextInput<'a, M> {
    input(placeholder, value).padding([0.0, S3]).size(crate::ui::tokens::FS_SM).line_height(LineHeight::Absolute(40.into())).style(style::input::settings_search)
}

/// A three-row text box (`components/ui/textarea.tsx`, `rows={3}`): 16/22 text, 10 by 12 px padding, 88 px high. Add
/// `.placeholder` and `.on_action`; `.height` changes the rows.
pub fn text_area<'a, M: Clone + 'a>(content: &'a text_editor::Content) -> TextEditor<'a, PlainText, M> {
    text_editor(content).size(FS_BODY).line_height(LineHeight::Absolute(22.into())).padding([10.0, S3]).height(88).style(style::input::editor)
}

/// [`text_area`] with no fill or edge of its own, for a box that draws them (the chat composer).
pub fn text_area_bare<'a, M: Clone + 'a>(content: &'a text_editor::Content) -> TextEditor<'a, PlainText, M> {
    text_area(content).style(style::input::composer)
}
