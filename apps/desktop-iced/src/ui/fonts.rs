//! Google Sans Flex, the web UI's font (SIL OFL 1.1, `assets/fonts/OFL-GoogleSansFlex.txt`).
//!
//! The web UI ships it as two variable woff2 subsets (latin, latin-ext). Iced needs TrueType, so the bundled files are
//! static instances at the four weights the UI uses, each with both subsets merged, made with fontTools from those
//! woff2 files. Register them with the program and make [`SANS`] the default:
//!
//! ```ignore
//! iced::daemon(..).font(fonts::REGULAR_TTF).font(fonts::MEDIUM_TTF).font(fonts::SEMIBOLD_TTF).font(fonts::BOLD_TTF)
//!     .default_font(fonts::SANS)
//! ```

use iced::font::{Family, Weight};
use iced::Font;

pub const REGULAR_TTF: &[u8] = include_bytes!("../../assets/fonts/GoogleSansFlex-Regular.ttf");
pub const MEDIUM_TTF: &[u8] = include_bytes!("../../assets/fonts/GoogleSansFlex-Medium.ttf");
pub const SEMIBOLD_TTF: &[u8] = include_bytes!("../../assets/fonts/GoogleSansFlex-SemiBold.ttf");
pub const BOLD_TTF: &[u8] = include_bytes!("../../assets/fonts/GoogleSansFlex-Bold.ttf");

/// Every bundled face, for `.font(..)` on the program or `iced_test`'s `Settings::fonts`.
pub const ALL: [&[u8]; 4] = [REGULAR_TTF, MEDIUM_TTF, SEMIBOLD_TTF, BOLD_TTF];

const FAMILY: Family = Family::Name("Google Sans Flex");

/// Body text, 400.
pub const SANS: Font = Font { family: FAMILY, ..Font::DEFAULT };
/// Rows, menu items and secondary buttons (`font-medium`), 500.
pub const MEDIUM: Font = Font { weight: Weight::Medium, ..SANS };
/// Buttons and tooltips (`font-semibold`), 600.
pub const SEMIBOLD: Font = Font { weight: Weight::Semibold, ..SANS };
/// Headings and names (`font-bold`), 700.
pub const BOLD: Font = Font { weight: Weight::Bold, ..SANS };
/// Code (`--mono`): the system monospace.
pub const MONO: Font = Font::MONOSPACE;

#[cfg(test)]
mod tests {
    #[test]
    fn the_bundled_faces_are_truetype() {
        for face in super::ALL {
            assert_eq!(&face[..4], &[0, 1, 0, 0], "a TrueType outline font");
            assert!(face.len() > 50_000);
        }
    }
}
