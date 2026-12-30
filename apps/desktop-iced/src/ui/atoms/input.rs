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

/// A three-row text box (`components/ui/textarea.tsx`, `rows={3}`): 16/22 text, 10 by 12 px padding, 88 px high. Add
/// `.placeholder` and `.on_action`; `.height` changes the rows.
pub fn text_area<'a, M: Clone + 'a>(content: &'a text_editor::Content) -> TextEditor<'a, PlainText, M> {
    text_editor(content).size(FS_BODY).line_height(LineHeight::Absolute(22.into())).padding([10.0, S3]).height(88).style(style::input::editor)
}
