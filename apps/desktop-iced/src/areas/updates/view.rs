//! The update dialog (`update-dialog.tsx`): "Update available", 1040 px wide so the release notes read as lines, with
//! the versions, the release date, the notes, a progress bar while it downloads, and Later / "Update and restart". A
//! copy that can't update itself (portable, or not installed by an installer) gets "Download the portable build",
//! which opens the release page.

use dissent_app::updates::UpdateInfo;
use iced::widget::text::LineHeight;
use iced::widget::{container, row, text, Column, Space};
use iced::{Background, Element, Length, Padding};

use super::{Msg, Phase, State};
use crate::ui::modal::{self, Layer};
use crate::ui::style::button::Button as B;
use crate::ui::{fonts, style, tokens, Icon, Kit, Palette};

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

fn lh(px: f32) -> LineHeight {
    LineHeight::Absolute(px.into())
}

fn body<'a>(t: impl text::IntoFragment<'a>) -> text::Text<'a> {
    text(t).size(tokens::FS_BODY).line_height(lh(22.0)).style(style::text::strong)
}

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
            Block::List(items) => Column::with_children(items.into_iter().map(|item| {
                row![container(container(Space::new()).width(5).height(5).style(dot)).center_y(22).width(20).padding(Padding { left: 7.0, ..Padding::ZERO }), body(item).width(Length::Fill)].into()
            }))
            .spacing(2)
            .into(),
        });
    }
    col.into()
}

fn dot(t: &iced::Theme) -> container::Style {
    container::Style { background: Some(Background::Color(Palette::of(t).text_strong)), border: iced::border::rounded(3), ..Default::default() }
}

impl State {
    /// The update dialog while it is open (`Msg::OpenDialog`).
    pub fn layers<'a>(&'a self, kit: &'a Kit) -> Vec<Layer<'a, Msg>> {
        let Some(info) = &self.dialog else { return Vec::new() };
        let busy = self.busy();
        let portable = info.portable;
        let mut d = modal::dialog("Update available").width(1040.0).close(&kit.icons, Msg::Later);
        if portable {
            d = d
                .push(body("A new version is available. Download the portable build."))
                .push(muted(format!("Version {} is available. You have {}.", info.version, info.current_version)))
                .push(release_notes(info))
                .action(modal::btn("Later", Some(Msg::Later), B::Outline))
                .action(modal::btn_icon(&kit.icons, Icon::Download, "Download the portable build", Some(Msg::ReleasePage), B::Primary));
        } else {
            d = d.push(body(format!("Version {} is available. You have {}.", info.version, info.current_version)));
            if let Some(date) = &info.date {
                d = d.push(muted(format!("Released {date}")));
            }
            d = d.push(release_notes(info));
            if let Phase::Downloading { done, total } = &self.phase {
                let share = total.filter(|t| *t > 0).map_or(0.0, |t| (*done as f32 / t as f32).min(1.0));
                let bar = container(container(Space::new()).width(Length::FillPortion((share * 1000.0) as u16)).height(8).style(|t: &iced::Theme| container::Style {
                    background: Some(Background::Color(Palette::of(t).accent)),
                    ..Default::default()
                }));
                let rest = Space::new().width(Length::FillPortion(((1.0 - share) * 1000.0) as u16));
                d = d.push(
                    container(row![bar, rest])
                        .width(Length::Fill)
                        .height(8)
                        .clip(true)
                        .style(|t: &iced::Theme| container::Style { background: Some(Background::Color(Palette::of(t).rail)), border: iced::border::rounded(4), ..Default::default() }),
                );
            }
            if let Some(status) = self.dialog_status() {
                d = d.push(muted(status));
            }
            d = d
                .action(modal::btn("Later", (!busy).then_some(Msg::Later), B::Outline))
                .action(modal::btn_icon(&kit.icons, Icon::Download, "Update and restart", (!busy).then_some(Msg::Install), B::Primary));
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
    use super::*;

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
        let mut ui = iced_test::Simulator::with_size(settings, (1600.0, 900.0), modal::host(base, state.layers(&kit)));
        let snap = ui.snapshot(&crate::ui::palette::theme(crate::ui::Mode::Dark)).expect("snapshot");
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/ui-shots/dialogs");
        std::fs::create_dir_all(&dir).expect("shot dir");
        let _ = std::fs::remove_file(dir.join("iced-update-wgpu.png"));
        snap.matches_image(dir.join("iced-update.png")).expect("write the snapshot");
    }
}
