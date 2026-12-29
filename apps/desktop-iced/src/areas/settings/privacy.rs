//! Settings › Contacts & privacy (`settings/privacy-page.tsx`): adding by address, who can call you, link previews and
//! the friends list, on the engine; photo details and the public DNS fallback, in `shell.json` (through
//! [`super::ShellEdit`]). Each change shows at once and rolls back with the error if saving fails. Direct message
//! permissions and the blocked list live on the Friends page, as in the web UI.

use dissent_core::{CallPolicy, Engine};
use iced::Task;

use super::{blocking, err, fail};
use crate::areas::Cx;

/// What the page shows from the engine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct View {
    pub discovery: bool,
    pub calls: CallPolicy,
    pub previews: bool,
    /// Link previews are off while the IP address is hidden.
    pub previews_blocked: bool,
    pub friends_shared: bool,
}

/// One change on the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edit {
    Discovery(bool),
    Calls(CallPolicy),
    Previews(bool),
    FriendsShared(bool),
}

impl View {
    pub fn read(engine: &Engine) -> Self {
        Self {
            discovery: engine.address_discovery(),
            calls: engine.call_policy(),
            previews: engine.link_previews(),
            previews_blocked: engine.link_previews_blocked(),
            friends_shared: engine.friends_shared(),
        }
    }

    pub fn with(mut self, edit: Edit) -> Self {
        match edit {
            Edit::Discovery(on) => self.discovery = on,
            Edit::Calls(p) => self.calls = p,
            Edit::Previews(on) => self.previews = on,
            Edit::FriendsShared(on) => self.friends_shared = on,
        }
        self
    }
}

/// The call choices, in the page's order.
pub const CALLS: [(CallPolicy, &str); 3] = [(CallPolicy::Everyone, "Everyone"), (CallPolicy::Friends, "Friends only"), (CallPolicy::NoOne, "No one")];

#[derive(Default)]
pub struct State {
    pub view: Option<View>,
}

#[derive(Clone, Debug)]
pub enum Msg {
    Loaded(Result<View, String>),
    Edit(Edit),
    Saved { before: View, result: Result<(), String> },
}

fn m(msg: Msg) -> super::Msg {
    super::Msg::Privacy(msg)
}

fn apply(engine: &Engine, edit: Edit) -> Result<(), String> {
    match edit {
        Edit::Discovery(on) => engine.set_address_discovery(on),
        Edit::Calls(p) => engine.set_call_policy(p),
        Edit::Previews(on) => engine.set_link_previews(on),
        Edit::FriendsShared(on) => engine.set_friends_shared(on),
    }
    .map_err(err)
}

impl State {
    pub fn open(&mut self, cx: &Cx) -> Task<super::Msg> {
        let engine = cx.engine.clone();
        blocking(move || Ok(View::read(&engine)), |r| m(Msg::Loaded(r)))
    }

    pub fn flush(&mut self, _cx: &Cx) -> Task<super::Msg> {
        Task::none()
    }

    pub fn update(&mut self, msg: Msg, cx: &Cx) -> Task<super::Msg> {
        match msg {
            Msg::Loaded(r) => {
                self.view = r.ok();
                Task::none()
            }
            Msg::Edit(edit) => {
                let Some(before) = self.view else { return Task::none() };
                self.view = Some(before.with(edit));
                let engine = cx.engine.clone();
                blocking(move || apply(&engine, edit), move |result| m(Msg::Saved { before, result }))
            }
            Msg::Saved { before, result } => match result {
                Ok(()) => Task::none(),
                Err(e) => {
                    self.view = Some(before);
                    fail(e)
                }
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_edit_changes_only_its_own_setting() {
        let v = View { discovery: true, calls: CallPolicy::Everyone, previews: false, previews_blocked: false, friends_shared: false };
        assert_eq!(v.with(Edit::Calls(CallPolicy::NoOne)), View { calls: CallPolicy::NoOne, ..v });
        assert!(!v.with(Edit::Discovery(false)).discovery);
        assert!(v.with(Edit::Previews(true)).previews);
        assert!(v.with(Edit::FriendsShared(true)).friends_shared);
    }
}
