//! The recovery dialogs on screen, in the kit's dialog box.

use dissent_core::{RecoveryGuardian, RecoveryView};
use dissent_ui_model::recovery as rules;
use iced::widget::text::LineHeight;
use iced::widget::{button, checkbox, column, container, progress_bar, row, text, Column};
use iced::{Alignment, Element, Font, Length, Theme};

use super::{Approve, Dialog, Msg, Recover};
use crate::ui::avatar::{Avatar, AvatarSize};
use crate::ui::style::button::Button as B;
use crate::ui::{fonts, modal, style, tokens, Icon, Kit, Palette, Pill};

fn lh(px: f32) -> LineHeight {
    LineHeight::Absolute(px.into())
}

fn primary<'a>(label: &'a str, msg: Option<Msg>) -> button::Button<'a, Msg> {
    modal::btn(label, msg, B::Primary)
}

fn outline<'a>(label: &'a str, msg: Option<Msg>) -> button::Button<'a, Msg> {
    modal::btn(label, msg, B::Outline)
}

/// `text-ui` in a colour.
fn ui_text<'a>(t: impl text::IntoFragment<'a>) -> text::Text<'a> {
    text(t).size(tokens::FS_UI).line_height(lh(20.0))
}

fn error<'a>(e: &'a Option<String>) -> Option<Element<'a, Msg>> {
    e.as_deref().map(|e| ui_text(e).style(style::text::danger).into())
}

/// A warning box (`startup/gate.tsx` `Callout warn`): panel fill, border, the circle-alert and the text in the
/// warning colour.
fn warn<'a>(kit: &'a Kit, body: String) -> Element<'a, Msg> {
    let mark = container(kit.icons.themed(Icon::CircleAlert, 16.0, |p| p.warn)).padding(iced::Padding { top: 2.0, ..iced::Padding::ZERO });
    let body = ui_text(body).style(|t: &Theme| text::Style { color: Some(Palette::of(t).warn) }).width(Length::Fill);
    container(row![mark, body].spacing(tokens::S3)).padding([14.0, tokens::S4]).width(Length::Fill).style(style::container::card).into()
}

/// A read-only link field (`font-mono text-meta`) and an outline Copy button with its icon.
fn mono_input<'a>(kit: &'a Kit, value: &'a str, what: &'a str) -> Element<'a, Msg> {
    let copy = Msg::Copy { what: what.to_string(), text: value.to_string() };
    row![
        modal::input("", value).font(fonts::MONO).size(tokens::FS_META).width(Length::Fill),
        modal::btn_icon(&kit.icons, Icon::Copy, "Copy", Some(copy), B::Outline),
    ]
    .spacing(tokens::S2)
    .align_y(Alignment::Center)
    .into()
}

fn heading(t: &str) -> Element<'_, Msg> {
    ui_text(t).font(fonts::SEMIBOLD).style(style::text::strong).into()
}

pub fn dialog<'a>(d: &'a Dialog, kit: &'a Kit) -> Element<'a, Msg> {
    match d {
        Dialog::Recover(r) => recover(r, kit),
        Dialog::Approve(a) => approve(a, kit),
    }
}

fn recover<'a>(r: &'a Recover, kit: &'a Kit) -> Element<'a, Msg> {
    let d = modal::dialog("Recover your account")
        .description("Your guardians vouch for the new key on this device. Nobody sends you the old key.")
        .wide()
        .close(&kit.icons, Msg::Close);
    match &r.status {
        None => d.push(text("Loading…").size(tokens::FS_BODY).style(style::text::muted)).into(),
        Some(None) => {
            let ready = !r.lost.trim().is_empty() && !r.busy;
            let mut d = d
                .push(
                    column![
                        heading("The account you lost"),
                        modal::input("Its account id, or the dissent://guardians/… link from Settings › Recovery", &r.lost).on_input(Msg::Lost).on_submit(Msg::Start),
                    ]
                    .spacing(tokens::S2),
                )
                .push(
                    ui_text("A friend can tell you your account id: it is on your profile card. This device keeps the new key you just made, so save its recovery phrase too.")
                        .style(style::text::muted),
                );
            if let Some(e) = error(&r.error) {
                d = d.push(e);
            }
            d.action(primary("Start recovery", ready.then_some(Msg::Start))).into()
        }
        Some(Some(v)) => progress(d, r, v, kit),
    }
}

fn guardian_row<'a>(g: &'a RecoveryGuardian, kit: &'a Kit) -> Element<'a, Msg> {
    let name = g.display_name.clone().unwrap_or_else(|| format!("Guardian ·{}", g.suffix));
    let (pill, icon) = match g.state.as_str() {
        "approved" => (Some(Pill::Success), Some(Icon::Check)),
        "declined" => (Some(Pill::Danger), Some(Icon::X)),
        _ => (None, None),
    };
    let mut state = row![].spacing(4).align_y(Alignment::Center);
    if let Some(i) = icon {
        state = state.push(kit.icons.themed(i, 14.0, move |p| if pill == Some(Pill::Success) { p.success_text } else { p.danger_text }));
    }
    state = state.push(text(rules::state_label(&g.state)).size(tokens::FS_META).font(fonts::SEMIBOLD));
    row![
        Avatar::new(&g.root_id, g.display_name.as_deref().unwrap_or("Guardian")).size(AvatarSize::Sm),
        column![
            text(name.clone()).size(tokens::FS_BODY).line_height(lh(22.0)).style(style::text::strong),
            text(format!("·{}", g.suffix)).size(tokens::FS_META).line_height(lh(16.0)).font(fonts::MONO).style(style::text::muted)
        ]
        .width(Length::Fill),
        // Waiting is a plain pill on the rail colour (`bg-rail text-muted-foreground`).
        container(state).padding([2.0, 10.0]).style(move |t: &Theme| match pill {
            Some(k) => style::container::pill(Palette::of(t), k),
            None => {
                let p = Palette::of(t);
                container::Style { background: Some(p.rail.into()), text_color: Some(p.muted), border: iced::border::rounded(tokens::PILL), ..Default::default() }
            }
        }),
    ]
    .spacing(tokens::S3)
    .align_y(Alignment::Center)
    .padding([0.0, tokens::S2])
    .height(48)
    .into()
}

fn progress<'a>(d: modal::Dialog<'a, Msg>, r: &'a Recover, v: &'a RecoveryView, kit: &'a Kit) -> Element<'a, Msg> {
    // `grid-cols-[minmax(0,1fr)_auto] gap-s-4`: the steps and the warning on the left, the link's QR code beside them.
    let steps = column![
        heading("1. Send this link to each guardian"),
        mono_input(kit, &v.request_link, "Recovery link"),
        container(heading("2. Call them, and read out this code")).padding(iced::Padding { top: tokens::S2, ..iced::Padding::ZERO }),
        text(&v.code).size(28).line_height(lh(36.0)).font(Font { weight: iced::font::Weight::Bold, ..fonts::MONO }).style(style::text::strong),
        warn(kit, "Say the code out loud, on a call or face to face. Never send it with the link: hearing it from you is how a guardian knows it is really you.".into()),
    ]
    .spacing(tokens::S3)
    .width(Length::Fill);
    let send = row![steps].extend(r.qr.view()).spacing(tokens::S4).align_y(Alignment::Start);

    let mut answers = Column::new().spacing(tokens::S2);
    answers = answers.push(
        row![heading("3. Wait for their answers"), iced::widget::space::horizontal(), ui_text(rules::progress_text(v.approvals, v.threshold)).style(style::text::muted)]
            .align_y(Alignment::Center),
    );
    if v.threshold.is_some() {
        answers = answers.push(progress_bar(0.0..=1.0, rules::progress_fraction(v.approvals, v.threshold)).girth(6));
    }
    if v.guardians.is_empty() {
        answers = answers.push(ui_text("No answers yet. Each one shows up here as soon as a guardian approves or declines.").style(style::text::muted));
    } else {
        let rows = Column::with_children(v.guardians.iter().map(|g| guardian_row(g, kit))).spacing(2);
        answers = answers.push(container(rows).padding(tokens::S2).width(Length::Fill).style(style::container::card));
    }
    if let Some(t) = rules::invites_text(v.invites) {
        answers = answers.push(ui_text(t).style(style::text::muted));
    }
    let add = (!r.pasted.trim().is_empty()).then_some(Msg::Add);
    answers = answers.push(
        container(
            row![
                modal::input("A guardian sent you a link? Paste it here: dissent://approve/…, guardians/… or invite/…", &r.pasted).on_input(Msg::Pasted).on_submit(Msg::Add).width(Length::Fill),
                outline("Add", add),
            ]
            .spacing(tokens::S2)
            .align_y(Alignment::Center),
        )
        .padding(iced::Padding { top: tokens::S2, ..iced::Padding::ZERO }),
    );
    if let Some(e) = error(&r.error) {
        answers = answers.push(e);
    }
    let finish = (v.ready && !r.busy).then_some(Msg::Finish);
    let body = |t: String| text(t).size(tokens::FS_BODY).line_height(lh(22.0));
    d.push(row![body("Recovering account ".into()).style(style::text::body), body(format!("·{}", v.old_suffix)).font(fonts::MONO).style(style::text::strong), body(".".into())])
        .push(container(send).padding(tokens::S4).width(Length::Fill).style(style::container::card))
        .push(answers)
        .action(outline("Cancel recovery", Some(Msg::AskCancel)))
        .action(outline("Close", Some(Msg::Close)))
        .action(modal::btn_icon(&kit.icons, Icon::KeyRound, "Finish recovery", finish, B::Primary))
        .into()
}

fn approve<'a>(a: &'a Approve, kit: &'a Kit) -> Element<'a, Msg> {
    let d = modal::dialog("A friend asks you to approve a recovery")
        .description("Approving lets their new key replace their account. Check it is really them first.")
        .close(&kit.icons, Msg::Close);
    let request = match &a.request {
        None => return d.push(text("Reading the request…").size(tokens::FS_BODY).style(style::text::muted)).into(),
        Some(Err(e)) => return d.push(ui_text(e).style(style::text::danger)).action(outline("Close", Some(Msg::Close))).into(),
        Some(Ok(r)) => r,
    };
    let name = request.old_name.clone().unwrap_or_else(|| format!("Account ·{}", request.old_suffix));
    if let Some((approved, view)) = &a.result {
        let said = if *approved { format!("You approved {name}'s new key.") } else { format!("You declined {name}'s request.") };
        let note = if view.delivered { "Their new device has your answer.".to_string() } else { view.note.clone().unwrap_or_else(|| "Their new device could not be reached.".into()) };
        let mut d = d.push(text(said).size(tokens::FS_BODY).line_height(lh(22.0)).style(style::text::strong)).push(ui_text(note).style(style::text::muted));
        if !view.delivered {
            if let Some(link) = &view.approval_link {
                d = d.push(mono_input(kit, link, "Approval link"));
            }
        }
        return d.action(primary("Done", Some(Msg::Close))).into();
    }
    let who = container(
        row![
            Avatar::new(&request.old_root, request.old_name.as_deref().unwrap_or(&request.old_suffix)).size(AvatarSize::Md),
            column![
                text(name.clone()).size(tokens::FS_BODY).line_height(lh(22.0)).font(fonts::SEMIBOLD).style(style::text::strong),
                text(format!("·{} → new key ·{}", request.old_suffix, request.new_suffix)).size(tokens::FS_META).line_height(lh(16.0)).font(fonts::MONO).style(style::text::muted),
            ]
            .width(Length::Fill),
        ]
        .spacing(tokens::S3)
        .align_y(Alignment::Center),
    )
    .padding([tokens::S3, tokens::S4])
    .width(Length::Fill)
    .style(style::container::card);
    let mut d = d.push(who);
    if request.already_moved {
        d = d.push(warn(kit, format!("{name}'s account already moved to another key. Someone may have recovered it already, maybe not them. Decline unless they tell you on a call that this new request is theirs.")));
    } else if let Some(ms) = request.key_changed_ms {
        let day = chrono::DateTime::from_timestamp_millis(ms as i64).map(|t| t.with_timezone(&chrono::Local).format("%-m/%-d/%Y").to_string()).unwrap_or_default();
        d = d.push(warn(kit, format!("{name}'s key changed on {day}. Compare safety numbers with them before you approve anything.")));
    }
    match request.listed {
        Some(true) => d = d.push(ui_text("You are one of their guardians.").style(style::text::muted)),
        Some(false) => d = d.push(warn(kit, "You are not on their guardian list, so your approval will not count toward their recovery.".into())),
        None => d = d.push(ui_text("This device does not hold their guardian list. Your approval counts only if they named you.").style(style::text::muted)),
    }
    d = d.push(
        container(
            row![
                container(kit.icons.themed(Icon::ShieldAlert, 16.0, |p| p.accent_text)).padding(iced::Padding { top: 2.0, ..iced::Padding::ZERO }),
                ui_text(format!("Call {name} or meet them. Someone who took over their account, or their messages, could send you this link. Approve only when you have heard from them yourself."))
                    .style(style::text::body)
                    .width(Length::Fill),
            ]
            .spacing(tokens::S3),
        )
        .padding([tokens::S3, tokens::S4])
        .width(Length::Fill)
        .style(style::container::card),
    );
    d = d.push(
        column![
            heading("The code on their screen, as they read it to you"),
            modal::input("123 456 789", &a.code).on_input(Msg::Code).font(fonts::MONO),
        ]
        .spacing(tokens::S2),
    );
    d = d.push(
        checkbox(a.heard)
            .label(format!("I heard this code from {name} directly, by voice or in person"))
            .on_toggle(Msg::Heard)
            .size(20)
            .spacing(tokens::S3)
            .text_size(tokens::FS_UI)
            .text_line_height(lh(20.0))
            .style(style::checkbox::field),
    );
    if !request.shared_servers.is_empty() && request.reachable {
        d = d.push(
            checkbox(a.invites)
                .label(format!("Also send invites to the servers you share: {}", request.shared_servers.join(", ")))
                .on_toggle(Msg::SendInvites)
                .size(20)
                .spacing(tokens::S3)
                .text_size(tokens::FS_UI)
                .text_line_height(lh(20.0))
                .style(style::checkbox::field),
        );
    }
    if let Some(e) = error(&a.error) {
        d = d.push(e);
    }
    d = d.push(ui_text("If anything feels off, or you cannot reach them, decline. They can ask again.").style(style::text::muted));
    let can_approve = !a.busy && rules::code_ready(&a.code) && a.heard;
    // Decline is the main button: it is what to do when in doubt.
    d.action(outline("Approve", can_approve.then_some(Msg::Answer(true)))).action(primary("Decline", (!a.busy).then_some(Msg::Answer(false)))).into()
}
