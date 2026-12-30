//! The update dialog (`update-dialog.tsx`): "Update available", 1040 px wide so the release notes read as lines, with
//! the versions, the release date, the notes, a progress bar while it downloads, and Later / "Update and restart". A
//! copy that can't update itself (portable, or not installed by an installer) gets "Download the portable build",
//! which opens the release page.

use dissent_app::updates::UpdateInfo;
use iced::widget::{text, Column};
use iced::{Element, Length};

use super::{Msg, Phase, State};
use crate::ui::atoms::{btn, btn_icon, lh, progress_lg, ButtonKind as B};
use crate::ui::molecules::bullet_list;
use crate::ui::organisms::{dialog, Layer};
use crate::ui::{fonts, style, tokens, Icon, Kit};

/// A block of the release notes, as the web UI's `ReleaseNotes` reads Markdown: "## …" lines are dropped (the dialog
/// names the version), deeper headings become small headings, "- ", "* " and "• " lines become a bullet list, and
/// anything else is a line of text. Nothing else is parsed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Block {
    Heading(String),
    List(Vec<String>),
    Line(String),
}

pub fn notes(text: &str) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut list: Vec<String> = Vec::new();
    let flush = |blocks: &mut Vec<Block>, list: &mut Vec<String>| {
        if !list.is_empty() {
            blocks.push(Block::List(std::mem::take(list)));
        }
    };
    for raw in text.lines() {
        let line = raw.trim();
        if let Some(item) = ["- ", "* ", "• "].iter().find_map(|b| line.strip_prefix(b)) {
            list.push(item.trim_start().to_string());
            continue;
        }
        flush(&mut blocks, &mut list);
        let hashes = line.chars().take_while(|c| *c == '#').count();
        if (1..=6).contains(&hashes) && line[hashes..].starts_with(char::is_whitespace) {
            if hashes >= 3 {
                blocks.push(Block::Heading(line[hashes..].trim().to_string()));
            }
            continue;
        }
        if !line.is_empty() {
            blocks.push(Block::Line(line.to_string()));
        }
    }
    flush(&mut blocks, &mut list);
    blocks
}

/// The dialog's text: 16 px on 22, strong.
fn body<'a>(t: impl text::IntoFragment<'a>) -> text::Text<'a> {
    text(t).size(tokens::FS_BODY).line_height(lh(22.0)).style(style::text::strong)
}

/// The same, muted.
fn muted<'a>(t: impl text::IntoFragment<'a>) -> text::Text<'a> {
    text(t).size(tokens::FS_BODY).line_height(lh(22.0)).style(style::text::muted)
}

fn release_notes<'a>(info: &'a UpdateInfo) -> Element<'a, Msg> {
    let Some(text_) = info.notes.as_deref().filter(|n| !n.trim().is_empty()) else { return muted("No release notes.").into() };
    let mut col = Column::new().spacing(tokens::S2);
    for block in notes(text_) {
        col = col.push(match block {
            Block::Heading(h) => Element::from(body(h).font(fonts::SEMIBOLD)),
            Block::Line(l) => body(l).into(),
            Block::List(items) => bullet_list(items.into_iter().map(|item| body(item).width(Length::Fill).into()).collect(), 22.0),
        });
    }
    col.into()
}

impl State {
    /// The update dialog while it is open (`Msg::OpenDialog`).
    pub fn layers<'a>(&'a self, kit: &'a Kit) -> Vec<Layer<'a, Msg>> {
        let Some(info) = &self.dialog else { return Vec::new() };
        let busy = self.busy();
        let portable = info.portable;
        let mut d = dialog("Update available").width(1040.0).close(&kit.icons, Msg::Later);
        if portable {
            d = d
                .push(body("A new version is available. Download the portable build."))
                .push(muted(format!("Version {} is available. You have {}.", info.version, info.current_version)))
                .push(release_notes(info))
                .action(btn("Later", Some(Msg::Later), B::Outline))
                .action(btn_icon(&kit.icons, Icon::Download, "Download the portable build", Some(Msg::ReleasePage), B::Primary));
        } else {
            d = d.push(body(format!("Version {} is available. You have {}.", info.version, info.current_version)));
            if let Some(date) = &info.date {
                d = d.push(muted(format!("Released {date}")));
            }
            d = d.push(release_notes(info));
            if let Phase::Downloading { done, total } = &self.phase {
                let share = total.filter(|t| *t > 0).map_or(0.0, |t| (*done as f32 / t as f32).min(1.0));
                d = d.push(progress_lg(share));
            }
            if let Some(status) = self.dialog_status() {
                d = d.push(muted(status));
            }
            d = d
                .action(btn("Later", (!busy).then_some(Msg::Later), B::Outline))
                .action(btn_icon(&kit.icons, Icon::Download, "Update and restart", (!busy).then_some(Msg::Install), B::Primary));
        }
        let close = (!busy).then_some(Msg::Later);
        vec![Layer::new(d, close)]
    }

    /// The dialog's status line: the download's size so far, then "Restarting…".
    fn dialog_status(&self) -> Option<String> {
        let mb = |b: u64| format!("{:.1} MB", b as f64 / 1_048_576.0);
        match &self.phase {
            Phase::Downloading { done, total: Some(total) } if *total > 0 => Some(format!("{} of {}", mb(*done), mb(*total))),
            Phase::Downloading { done, .. } if *done == 0 => Some("Downloading…".into()),
            Phase::Downloading { done, .. } => Some(format!("{} downloaded", mb(*done))),
            Phase::Installing => Some("Restarting…".into()),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use iced::widget::{container, Space};

    use super::*;
    use crate::ui::templates::host;

    #[test]
    fn release_notes_read_as_the_web_ui_reads_them() {
        let text = "## 0.1.44 - 2026-12-29\n### Added\n- One\n* Two\n\n### Fixed\n• Three\nThanks.";
        assert_eq!(
            notes(text),
            vec![
                Block::Heading("Added".into()),
                Block::List(vec!["One".into(), "Two".into()]),
                Block::Heading("Fixed".into()),
                Block::List(vec!["Three".into()]),
                Block::Line("Thanks.".into()),
            ]
        );
        assert!(notes("#hashtag").contains(&Block::Line("#hashtag".into())));
    }

    /// `cargo test -p dissent-desktop-iced --lib updates::view::tests::shot -- --ignored` writes
    /// `target/ui-shots/dialogs/iced-update-wgpu.png`.
    #[test]
    #[ignore = "writes a screenshot"]
    fn shot() {
        let kit = Kit::new(crate::ui::Mode::Dark);
        let state = State {
            phase: Phase::Idle,
            dialog: Some(UpdateInfo {
                version: "0.1.44".into(),
                current_version: "0.1.43".into(),
                date: Some("2026-12-29".into()),
                notes: Some(
                    "## 0.1.44 - 2026-12-29\n### Added\n- Match the dialogs to the shipped design\n- Add the update dialog\n### Fixed\n- Fix screenshots keeping the previous run file\nThanks to everyone who reported issues."
                        .into(),
                ),
                portable: false,
            }),
            dismissed: None,
        };
        let settings = iced_test::core::Settings {
            fonts: crate::ui::fonts::ALL.iter().map(|f| std::borrow::Cow::Borrowed(*f)).collect(),
            default_font: crate::ui::fonts::SANS,
            ..Default::default()
        };
        let base = container(Space::new()).width(Length::Fill).height(Length::Fill);
        let mut ui = iced_test::Simulator::with_size(settings, (1600.0, 900.0), host(base, state.layers(&kit)));
        let snap = ui.snapshot(&crate::ui::palette::theme(crate::ui::Mode::Dark)).expect("snapshot");
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/ui-shots/dialogs");
        std::fs::create_dir_all(&dir).expect("shot dir");
        let _ = std::fs::remove_file(dir.join("iced-update-wgpu.png"));
        snap.matches_image(dir.join("iced-update.png")).expect("write the snapshot");
    }
}
