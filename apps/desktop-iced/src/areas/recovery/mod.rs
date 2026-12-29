//! Guardian recovery (`components/recovery/recovery-dialogs.tsx`, `lib/recovery.ts`; docs/design/03-recovery-and-safety.md,
//! "Recovering a lost key"): the recovering device's dialog, which shows the link and code to give each guardian and
//! the answers as they come in, and the guardian's dialog, which approves only after the person read out the code on
//! their screen. Nothing here signs or sends by itself: every step is a button the person presses.
//!
//! Opened from Settings › Recovery ("Recover with guardians", a pasted friend's link), from the first-run screen
//! ("Continue and recover with guardians") and from `dissent://recover|guardians|approve/` links. Wiring: `WIRING.md`.

mod view;

#[cfg(test)]
mod tests;

use std::sync::Arc;

use dissent_core::{Engine, EngineEvent, RecoveryAnswerView, RecoveryRequestView, RecoveryView};
use dissent_ui_model::recovery::{self as rules, RecoveryLink};
use iced::Task;

use super::Cx;
use crate::ui::{Confirm, Kit, Layer, Qr};

/// What the area asks the app to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Out {
    Toast(String),
    Error(String),
}

/// The recovering device's dialog.
#[derive(Clone, Debug, Default)]
pub struct Recover {
    /// The recovery in progress, once read. `None` inside `Some` is "none in progress": the start form shows.
    pub status: Option<Option<RecoveryView>>,
    /// The start form's "account you lost".
    pub lost: String,
    /// The progress view's "paste a link from a guardian".
    pub pasted: String,
    pub busy: bool,
    pub error: Option<String>,
    /// The recovery link as a QR code, encoded when the link changes.
    pub qr: Qr,
}

/// The guardian's dialog for one request link.
#[derive(Clone, Debug)]
pub struct Approve {
    pub link: String,
    pub request: Option<Result<Arc<RecoveryRequestView>, String>>,
    pub code: String,
    pub heard: bool,
    pub invites: bool,
    pub busy: bool,
    pub error: Option<String>,
    /// Answered: approved or not, and what answering did.
    pub result: Option<(bool, RecoveryAnswerView)>,
}

#[derive(Clone, Debug)]
pub enum Dialog {
    Recover(Recover),
    Approve(Approve),
}

#[derive(Clone, Debug)]
pub enum Msg {
    /// Open the recovery dialog: the start form (filled with `start`), or the recovery in progress.
    OpenRecover { start: String },
    /// A pasted or opened recovery link: the dialog it belongs to.
    OpenLink(String),
    Status(u64, Result<Option<RecoveryView>, String>),
    Lost(String),
    Start,
    Started(u64, Result<RecoveryView, String>),
    Pasted(String),
    Add,
    /// A link was added to the recovery (`open` opens the dialog on success, for a `dissent://approve/` link).
    Added { id: u64, open: bool, result: Result<RecoveryView, String> },
    Finish,
    Finished(u64, Result<usize, String>),
    AskCancel,
    KeepRecovering,
    CancelRecovery,
    Cancelled(u64, Result<(), String>),
    /// Copy `text` and say "`what` copied".
    Copy { what: String, text: String },
    Request(u64, Result<Arc<RecoveryRequestView>, String>),
    Code(String),
    Heard(bool),
    SendInvites(bool),
    Answer(bool),
    Answered(u64, bool, Result<RecoveryAnswerView, String>),
    Close,
    Out(Out),
}

#[derive(Default)]
pub struct State {
    dialog: Option<(u64, Dialog)>,
    next_id: u64,
    /// "Cancel this recovery?", over the recovery dialog.
    cancel: Option<Confirm<()>>,
}

impl std::fmt::Debug for State {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("recovery::State").field("open", &self.dialog.as_ref().map(|(id, _)| id)).finish_non_exhaustive()
    }
}

fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static, done: impl FnOnce(T) -> Msg + Send + 'static) -> Task<Msg> {
    Task::perform(async move { tokio::task::spawn_blocking(f).await }, move |r| match r {
        Ok(v) => done(v),
        Err(e) => Msg::Out(Out::Error(e.to_string())),
    })
}

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

impl State {
    pub fn dialog(&self) -> Option<&Dialog> {
        self.dialog.as_ref().map(|(_, d)| d)
    }

    pub fn is_open(&self) -> bool {
        self.dialog.is_some()
    }

    fn open(&mut self, d: Dialog) -> u64 {
        self.next_id += 1;
        self.cancel = None;
        self.dialog = Some((self.next_id, d));
        self.next_id
    }

    fn recover(&mut self, id: u64) -> Option<&mut Recover> {
        match &mut self.dialog {
            Some((i, Dialog::Recover(r))) if *i == id => Some(r),
            _ => None,
        }
    }

    fn approve(&mut self, id: u64) -> Option<&mut Approve> {
        match &mut self.dialog {
            Some((i, Dialog::Approve(a))) if *i == id => Some(a),
            _ => None,
        }
    }

    fn open_recover(&mut self) -> Option<(u64, &mut Recover)> {
        match &mut self.dialog {
            Some((i, Dialog::Recover(r))) => Some((*i, r)),
            _ => None,
        }
    }

    fn open_approve(&mut self) -> Option<(u64, &mut Approve)> {
        match &mut self.dialog {
            Some((i, Dialog::Approve(a))) => Some((*i, a)),
            _ => None,
        }
    }

    /// A recovery changed (an answer arrived, it finished or was cancelled): the open recovery dialog reads it again.
    pub fn on_event(&mut self, event: &EngineEvent) -> bool {
        matches!(event, EngineEvent::RecoveryChanged) && matches!(self.dialog, Some((_, Dialog::Recover(_))))
    }

    pub fn flush(&mut self, cx: &Cx) -> Task<Msg> {
        match &self.dialog {
            Some((id, Dialog::Recover(_))) => read_status(cx.engine, *id),
            _ => Task::none(),
        }
    }

    pub fn update(&mut self, msg: Msg, cx: &Cx) -> Task<Msg> {
        let task = self.step(msg, cx);
        // The recovery link's QR code follows the link shown (encoded only when it changed).
        if let Some((_, Dialog::Recover(r))) = &mut self.dialog {
            let link = r.status.as_ref().and_then(Option::as_ref).map_or("", |v| v.request_link.as_str());
            r.qr.set(link);
        }
        task
    }

    fn step(&mut self, msg: Msg, cx: &Cx) -> Task<Msg> {
        let engine = cx.engine.clone();
        match msg {
            Msg::OpenRecover { start } => {
                let id = self.open(Dialog::Recover(Recover { lost: start, ..Recover::default() }));
                read_status(&engine, id)
            }
            Msg::OpenLink(link) => match rules::recovery_link(&link) {
                RecoveryLink::Request(link) => {
                    let id = self.open(Dialog::Approve(Approve { link: link.clone(), request: None, code: String::new(), heard: false, invites: true, busy: false, error: None, result: None }));
                    blocking(move || engine.inspect_recovery_request(&link).map(Arc::new).map_err(err), move |r| Msg::Request(id, r))
                }
                // A guardian list starts the recovery it names, or joins the one in progress.
                RecoveryLink::Guardians(link) => {
                    // With no recovery running, the start form opens filled with the link.
                    let id = self.open(Dialog::Recover(Recover { lost: link.clone(), ..Recover::default() }));
                    blocking(
                        move || match engine.recovery() {
                            Ok(Some(_)) => engine.add_recovery_link(&link).map(Some).map_err(err),
                            Ok(None) => Ok(None),
                            Err(e) => Err(err(e)),
                        },
                        move |r| Msg::Status(id, r),
                    )
                }
                RecoveryLink::Approval(link) => {
                    blocking(move || engine.add_recovery_link(&link).map_err(err), |result| Msg::Added { id: 0, open: true, result })
                }
                RecoveryLink::Other => Task::done(Msg::Out(Out::Error(rules::NOT_A_RECOVERY_LINK.into()))),
            },
            Msg::Status(id, result) => {
                let Some(r) = self.recover(id) else { return Task::none() };
                match result {
                    Ok(view) => r.status = Some(view),
                    // An error keeps what was shown; a first read that fails shows the start form with the reason.
                    Err(e) => {
                        if r.status.is_none() {
                            r.status = Some(None);
                        }
                        r.error = Some(e);
                    }
                }
                Task::none()
            }
            Msg::Lost(text) => {
                if let Some((_, r)) = self.open_recover() {
                    r.lost = text;
                }
                Task::none()
            }
            Msg::Start => {
                let Some((id, r)) = self.open_recover() else { return Task::none() };
                let lost = r.lost.trim().to_string();
                if lost.is_empty() || r.busy {
                    return Task::none();
                }
                r.busy = true;
                r.error = None;
                blocking(move || engine.begin_recovery(&lost).map_err(err), move |r| Msg::Started(id, r))
            }
            Msg::Started(id, result) => {
                let Some(r) = self.recover(id) else { return Task::none() };
                r.busy = false;
                match result {
                    Ok(view) => r.status = Some(Some(view)),
                    Err(e) => r.error = Some(e),
                }
                Task::none()
            }
            Msg::Pasted(text) => {
                if let Some((_, r)) = self.open_recover() {
                    r.pasted = text;
                }
                Task::none()
            }
            Msg::Add => {
                let Some((id, r)) = self.open_recover() else { return Task::none() };
                let link = r.pasted.trim().to_string();
                if link.is_empty() {
                    return Task::none();
                }
                r.error = None;
                blocking(move || engine.add_recovery_link(&link).map_err(err), move |result| Msg::Added { id, open: false, result })
            }
            Msg::Added { id, open: true, result } => {
                let _ = id;
                match result {
                    Ok(view) => {
                        self.open(Dialog::Recover(Recover { status: Some(Some(view)), ..Recover::default() }));
                        Task::none()
                    }
                    Err(e) => Task::done(Msg::Out(Out::Error(e))),
                }
            }
            Msg::Added { id, open: false, result } => {
                let Some(r) = self.recover(id) else { return Task::none() };
                match result {
                    Ok(view) => {
                        r.status = Some(Some(view));
                        r.pasted.clear();
                    }
                    Err(e) => r.error = Some(e),
                }
                Task::none()
            }
            Msg::Finish => {
                let Some((id, r)) = self.open_recover() else { return Task::none() };
                if r.busy || !r.status.as_ref().and_then(Option::as_ref).is_some_and(|v| v.ready) {
                    return Task::none();
                }
                r.busy = true;
                Task::perform(async move { engine.finish_recovery().await.map_err(err) }, move |r| Msg::Finished(id, r))
            }
            Msg::Finished(id, result) => {
                let Some(r) = self.recover(id) else { return Task::none() };
                r.busy = false;
                match result {
                    Ok(servers) => {
                        self.dialog = None;
                        Task::done(Msg::Out(Out::Toast(rules::finished_text(servers))))
                    }
                    Err(e) => Task::done(Msg::Out(Out::Error(e))),
                }
            }
            Msg::AskCancel => {
                self.cancel = Some(
                    Confirm::new(
                        "Cancel this recovery?",
                        "Approvals you collected stop counting. You can start again, but your guardians must approve the new request.",
                        "Cancel recovery",
                        (),
                    )
                    .danger(),
                );
                Task::none()
            }
            Msg::KeepRecovering => {
                self.cancel = None;
                Task::none()
            }
            Msg::CancelRecovery => {
                self.cancel = None;
                let Some((id, _)) = self.open_recover() else { return Task::none() };
                blocking(move || engine.cancel_recovery().map_err(err), move |r| Msg::Cancelled(id, r))
            }
            Msg::Cancelled(id, result) => {
                let Some(r) = self.recover(id) else { return Task::none() };
                match result {
                    Ok(()) => {
                        r.status = Some(None);
                        r.pasted.clear();
                        Task::none()
                    }
                    Err(e) => Task::done(Msg::Out(Out::Error(e))),
                }
            }
            Msg::Copy { what, text } => Task::batch([iced::clipboard::write(text), Task::done(Msg::Out(Out::Toast(format!("{what} copied"))))]),
            Msg::Request(id, result) => {
                if let Some(a) = self.approve(id) {
                    a.request = Some(result);
                }
                Task::none()
            }
            Msg::Code(code) => {
                if let Some((_, a)) = self.open_approve() {
                    a.code = code;
                }
                Task::none()
            }
            Msg::Heard(on) => {
                if let Some((_, a)) = self.open_approve() {
                    a.heard = on;
                }
                Task::none()
            }
            Msg::SendInvites(on) => {
                if let Some((_, a)) = self.open_approve() {
                    a.invites = on;
                }
                Task::none()
            }
            Msg::Answer(approve) => {
                let Some((id, a)) = self.open_approve() else { return Task::none() };
                if a.busy || a.result.is_some() || !matches!(a.request, Some(Ok(_))) {
                    return Task::none();
                }
                // Approving needs the code they read out and the heard-it tick; declining needs nothing.
                if approve && !(rules::code_ready(&a.code) && a.heard) {
                    return Task::none();
                }
                a.busy = true;
                a.error = None;
                let (link, code, invites) = (a.link.clone(), a.code.clone(), approve && a.invites);
                Task::perform(
                    async move {
                        let code = approve.then_some(code);
                        engine.answer_recovery_request(&link, approve, code.as_deref(), invites).await.map_err(err)
                    },
                    move |r| Msg::Answered(id, approve, r),
                )
            }
            Msg::Answered(id, approved, result) => {
                let Some(a) = self.approve(id) else { return Task::none() };
                a.busy = false;
                match result {
                    Ok(view) => a.result = Some((approved, view)),
                    Err(e) => a.error = Some(e),
                }
                Task::none()
            }
            Msg::Close => {
                if self.cancel.take().is_none() {
                    self.dialog = None;
                }
                Task::none()
            }
            Msg::Out(_) => Task::none(),
        }
    }

    /// The open dialog and, over it, the cancel question.
    pub fn layers<'a>(&'a self, kit: &'a Kit) -> Vec<Layer<'a, Msg>> {
        let Some((_, d)) = &self.dialog else { return Vec::new() };
        let mut layers = vec![Layer::new(view::dialog(d, kit), Some(Msg::Close))];
        if let Some(c) = &self.cancel {
            layers.push(c.layer(|_| Msg::CancelRecovery, Msg::KeepRecovering));
        }
        layers
    }
}

fn read_status(engine: &Engine, id: u64) -> Task<Msg> {
    let engine = engine.clone();
    blocking(move || engine.recovery().map_err(err), move |r| Msg::Status(id, r))
}
