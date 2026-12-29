//! Settings › Devices (`settings/devices-page.tsx`): the devices that hold this identity, Remove for the others, the
//! code that links a new one, and both halves of linking. On the device with the identity, paste the new device's
//! code, approve, and copy the grant back; on the new device, paste the grant and finish, which stores the identity
//! and restarts the engine ([`super::Out::Restarted`]). A `dissent://link/` link fills the code box
//! ([`super::Msg::DeviceLink`]); the person still presses Approve.

use std::str::FromStr;

use dissent_core::{DeviceId, DeviceView};
use iced::Task;

use super::{blocking, err, fail, out, toast, Out};
use crate::areas::Cx;

#[derive(Default)]
pub struct State {
    pub devices: Option<Result<Vec<DeviceView>, String>>,
    pub code_in: String,
    pub grant_out: String,
    pub grant_in: String,
    pub busy: bool,
    /// The last link code this device made, shown with its QR code for the other device to scan or paste.
    pub link_code: String,
    pub link_qr: crate::ui::Qr,
}

#[derive(Clone, Debug)]
pub enum Msg {
    Loaded(Result<Vec<DeviceView>, String>),
    Revoke(String),
    Revoked(Result<Vec<DeviceView>, String>),
    LinkCode,
    LinkCodeMade(Result<String, String>),
    CodeIn(String),
    Approve,
    Approved(Result<String, String>),
    CopyGrant,
    GrantIn(String),
    Finish,
    Finished(Result<super::Fresh, String>),
}

fn m(msg: Msg) -> super::Msg {
    super::Msg::Devices(msg)
}

/// A device row's second line.
pub fn seen_line(d: &DeviceView) -> String {
    if d.this_device {
        "This device".into()
    } else {
        format!("Last seen {}", dissent_ui_model::time::stamp_label(d.last_seen_ms as i64, &chrono::Local, dissent_ui_model::time::Locale::EnUs))
    }
}

impl State {
    pub fn open(&mut self, cx: &Cx) -> Task<super::Msg> {
        let engine = cx.engine.clone();
        blocking(move || engine.devices().map_err(|e| format!("Could not load devices: {e}")), |r| m(Msg::Loaded(r)))
    }

    pub fn update(&mut self, msg: Msg, cx: &Cx) -> Task<super::Msg> {
        match msg {
            Msg::Loaded(r) => {
                self.devices = Some(r);
                Task::none()
            }
            Msg::Revoke(id) => {
                let Ok(device) = DeviceId::from_str(&id) else { return fail("That device id is not valid.") };
                let engine = cx.engine.clone();
                Task::perform(async move { engine.revoke_device(device).await.map_err(err) }, |r| m(Msg::Revoked(r)))
            }
            Msg::Revoked(r) => match r {
                Ok(list) => {
                    self.devices = Some(Ok(list));
                    toast("Device removed")
                }
                Err(e) => fail(e),
            },
            Msg::LinkCode => match cx.services.cloned() {
                Some(s) => blocking(move || dissent_app::identity::link_device_code(&s).map_err(err), |r| m(Msg::LinkCodeMade(r))),
                None => Task::none(),
            },
            Msg::LinkCodeMade(r) => match r {
                Ok(code) => {
                    self.link_qr.set(&code);
                    self.link_code.clone_from(&code);
                    Task::batch([iced::clipboard::write(code), toast("Link code copied")])
                }
                Err(e) => fail(e),
            },
            Msg::CodeIn(c) => {
                self.code_in = c;
                Task::none()
            }
            Msg::Approve => {
                let link = self.code_in.trim().to_string();
                if link.is_empty() {
                    return Task::none();
                }
                let engine = cx.engine.clone();
                blocking(move || engine.approve_device(&link).map_err(err), |r| m(Msg::Approved(r)))
            }
            Msg::Approved(r) => match r {
                Ok(grant) => {
                    self.grant_out = grant;
                    Task::batch([toast("New device approved. Send it the grant."), self.open(cx)])
                }
                Err(e) => fail(e),
            },
            Msg::CopyGrant => {
                if self.grant_out.is_empty() {
                    Task::none()
                } else {
                    Task::batch([iced::clipboard::write(self.grant_out.clone()), toast("Grant copied")])
                }
            }
            Msg::GrantIn(g) => {
                self.grant_in = g;
                Task::none()
            }
            Msg::Finish => {
                let grant = self.grant_in.trim().to_string();
                let Some(s) = cx.services.cloned() else { return Task::none() };
                if grant.is_empty() {
                    return Task::none();
                }
                self.busy = true;
                Task::perform(async move { dissent_app::identity::finish_device_link(&s, &grant).await.map(super::Fresh).map_err(err) }, |r| m(Msg::Finished(r)))
            }
            Msg::Finished(r) => {
                self.busy = false;
                match r {
                    Ok(super::Fresh(engine)) => {
                        self.grant_in.clear();
                        Task::batch([toast("This device is linked. Dissent is restarting."), out(Out::Restarted(engine))])
                    }
                    Err(e) => fail(e),
                }
            }
        }
    }
}
