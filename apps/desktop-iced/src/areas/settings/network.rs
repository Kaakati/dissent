//! Settings › Network (`settings/network-page.tsx`): the live status grid, Hide my IP address (off, behind relays,
//! through Tor, with the built-in Tor or the person's own), the relays in use with Pin and Turn off, relays offered by
//! servers, hosting a relay for a server, custom relays, number0's directory, and the local network switch.
//!
//! Settings are edited as a draft; Save network settings writes `network.json` and restarts the engine
//! (`Services::set_network_settings`), which goes to the app as [`super::Out::Restarted`]. A Hide my IP change asks
//! first and saves at once. The status and relay list refresh every 15 seconds while the page is open, and the home
//! relay every 5 seconds while the IP is hidden.

use std::str::FromStr;
use std::time::Duration;

use dissent_app::network::{RelayStatus, DEFAULT_TOR_SOCKS};
use dissent_app::tor::PrivacyStatus;
use dissent_app::network::NetworkSettings;
use dissent_core::{CommunityId, NetStatusView};
use dissent_ui_model::settings::{self as rules, IpChoice, DhtLine, TorLine, HOME_REFRESH_MS, NET_REFRESH_MS};
use iced::{Subscription, Task};

use super::{blocking, err, fail, out, toast, Ask, Out};
use crate::areas::Cx;

#[derive(Default)]
pub struct State {
    pub draft: Option<NetworkSettings>,
    pub net: Option<Result<NetStatusView, ()>>,
    pub relays: Option<Result<RelayStatus, String>>,
    pub privacy: Option<PrivacyStatus>,
    pub url: String,
    pub status: String,
    pub socks: String,
    pub saving: bool,
    /// The servers this person is in, id and name, for Host a relay.
    pub servers: Vec<(String, String)>,
    pub host_pick: Option<String>,
    pub host_url: String,
    pub checked: Option<(String, Result<u64, String>)>,
    pub checking: bool,
}

#[derive(Clone, Debug)]
pub enum Msg {
    Loaded(NetworkSettings, Vec<(String, String)>),
    Net(NetStatusView),
    Relays(Result<RelayStatus, String>),
    Privacy(PrivacyStatus),
    Refresh,
    Home,
    CommunityRelays(bool),
    PublicRelays(bool),
    N0Lookup(bool),
    Lan(bool),
    Pin(String),
    TurnOff(String),
    RemoveCustom(String),
    Url(String),
    AddRelay,
    Save(NetworkSettings),
    Saved(Result<(NetworkSettings, super::Fresh), String>),
    HideIp(IpChoice),
    WhichTor(bool),
    Socks(String),
    UseSocks,
    HostServer(String),
    HostUrl(String),
    CheckRelay,
    RelayChecked(String, Result<u64, String>),
    Publish,
    Published(Result<(), String>),
}

fn m(msg: Msg) -> super::Msg {
    super::Msg::Network(msg)
}

/// The settings for a Hide my IP choice, from the draft.
pub fn with_choice(draft: &NetworkSettings, choice: IpChoice, builtin: bool, socks: &str) -> NetworkSettings {
    NetworkSettings {
        hide_ip: choice != IpChoice::Off,
        tor: choice == IpChoice::Tor,
        tor_builtin: Some(builtin),
        tor_socks: socks.to_string(),
        ..draft.clone()
    }
}

/// The status grid's rows.
pub fn rows(net: &NetStatusView) -> Vec<(&'static str, String)> {
    let dht = net.dht.as_ref().map(|d| DhtLine { size_estimate: d.size_estimate as f64, confidence: d.confidence, firewalled: d.firewalled });
    let d = &net.dials;
    let dials = rules::format_dials(&d.by_source, d.failed, d.last_via.as_deref(), d.last_connect_ms);
    rules::net_rows(dht, net.peers, net.relay.as_deref(), dials)
}

impl State {
    pub fn open(&mut self, cx: &Cx) -> Task<super::Msg> {
        let Some(s) = cx.services.cloned() else { return Task::none() };
        let engine = cx.engine.clone();
        Task::batch([
            blocking(
                move || {
                    let servers = engine.communities().into_iter().map(|c| (c.id, c.name)).collect();
                    Ok((s.network_settings(), servers))
                },
                |r: Result<(NetworkSettings, Vec<(String, String)>), String>| match r {
                    Ok((n, servers)) => m(Msg::Loaded(n, servers)),
                    Err(e) => super::Msg::Out(Out::Error(e)),
                },
            ),
            self.refresh(cx),
        ])
    }

    fn refresh(&self, cx: &Cx) -> Task<super::Msg> {
        let engine = cx.engine.clone();
        let mut tasks = vec![Task::perform(async move { engine.net_status().await }, |n| m(Msg::Net(n)))];
        if let Some(s) = cx.services.cloned() {
            tasks.push(self.home(cx));
            if self.draft.as_ref().is_some_and(|d| d.hide_ip && d.tor) {
                tasks.push(Task::perform(async move { s.privacy_status().await }, |p| m(Msg::Privacy(p))));
            }
        }
        Task::batch(tasks)
    }

    fn home(&self, cx: &Cx) -> Task<super::Msg> {
        match cx.services.cloned() {
            Some(s) => blocking(move || Ok(s.relay_status()), |r| m(Msg::Relays(r))),
            None => Task::none(),
        }
    }

    pub fn subscription(&self) -> Subscription<super::Msg> {
        let mut subs = vec![iced::time::every(Duration::from_millis(NET_REFRESH_MS)).map(|_| m(Msg::Refresh))];
        if self.draft.as_ref().is_some_and(|d| d.hide_ip) {
            subs.push(iced::time::every(Duration::from_millis(HOME_REFRESH_MS)).map(|_| m(Msg::Home)));
        }
        Subscription::batch(subs)
    }

    /// The server Host a relay is for: the one picked, or the first.
    pub fn host_server(&self) -> Option<&str> {
        let picked = self.host_pick.as_deref().filter(|p| self.servers.iter().any(|(id, _)| id == p));
        picked.or_else(|| self.servers.first().map(|(id, _)| id.as_str()))
    }

    /// The last check, when it passed for the address now typed.
    pub fn passed(&self) -> Option<u64> {
        match &self.checked {
            Some((url, Ok(ms))) if *url == self.host_url.trim() => Some(*ms),
            _ => None,
        }
    }

    /// The Tor status line's input.
    pub fn tor_line(&self) -> Option<TorLine> {
        self.privacy.as_ref().map(|p| TorLine {
            ok: p.tor_ok,
            builtin: p.tor_builtin.unwrap_or(false),
            socks: p.tor_socks.clone(),
            error: p.tor_error.clone(),
            obsolete: p.tor_obsolete,
        })
    }

    fn edit(&mut self, f: impl FnOnce(&mut NetworkSettings)) -> Task<super::Msg> {
        if let Some(d) = self.draft.as_mut() {
            f(d);
        }
        Task::none()
    }

    pub fn update(&mut self, msg: Msg, cx: &Cx) -> Task<super::Msg> {
        match msg {
            Msg::Loaded(n, servers) => {
                self.socks = if n.tor_socks.is_empty() { DEFAULT_TOR_SOCKS.to_string() } else { n.tor_socks.clone() };
                self.draft = Some(n);
                self.servers = servers;
                self.refresh(cx)
            }
            Msg::Net(n) => {
                self.net = Some(Ok(n));
                Task::none()
            }
            Msg::Relays(r) => {
                self.relays = Some(r);
                Task::none()
            }
            Msg::Privacy(p) => {
                self.privacy = Some(p);
                Task::none()
            }
            Msg::Refresh => self.refresh(cx),
            Msg::Home => self.home(cx),
            Msg::CommunityRelays(on) => self.edit(|d| d.use_community_relays = on),
            Msg::PublicRelays(on) => self.edit(|d| d.use_public_relays = on),
            Msg::N0Lookup(on) => self.edit(|d| d.use_n0_lookup = on),
            Msg::Lan(on) => self.edit(|d| d.lan_discovery = on),
            Msg::Pin(url) => self.edit(|d| d.pinned = rules::toggle(&d.pinned, &url)),
            Msg::TurnOff(url) => self.edit(|d| d.disabled = rules::toggle(&d.disabled, &url)),
            Msg::RemoveCustom(url) => self.edit(|d| d.relays.retain(|r| *r != url)),
            Msg::Url(u) => {
                self.url = u;
                Task::none()
            }
            Msg::AddRelay => {
                let Some(d) = self.draft.as_mut() else { return Task::none() };
                match rules::check_custom_relay(&self.url, d.relays.len()) {
                    Ok(url) => {
                        if !d.relays.contains(&url) {
                            d.relays.push(url);
                        }
                        self.url.clear();
                        self.status.clear();
                    }
                    Err(e) => self.status = e,
                }
                Task::none()
            }
            Msg::Save(next) => {
                let Some(s) = cx.services.cloned() else { return Task::none() };
                self.saving = true;
                Task::perform(async move { s.set_network_settings(&next).await.map(|(n, e)| (n, super::Fresh(e))).map_err(err) }, |r| m(Msg::Saved(r)))
            }
            Msg::Saved(r) => {
                self.saving = false;
                match r {
                    Ok((saved, super::Fresh(engine))) => {
                        self.draft = Some(saved);
                        self.privacy = None;
                        Task::batch([toast("Network settings saved. The engine restarted."), out(Out::Restarted(engine))])
                    }
                    Err(e) => fail(e),
                }
            }
            Msg::HideIp(choice) => {
                let Some(d) = self.draft.as_ref() else { return Task::none() };
                if IpChoice::of(d.hide_ip, d.tor) == choice {
                    return Task::none();
                }
                let next = with_choice(d, choice, d.tor_builtin(), self.socks.trim());
                Task::done(super::Msg::Ask(Ask::HideIp(Box::new(next))))
            }
            Msg::WhichTor(builtin) => {
                let Some(d) = self.draft.as_ref() else { return Task::none() };
                if d.tor_builtin() == builtin {
                    return Task::none();
                }
                let next = with_choice(d, IpChoice::Tor, builtin, self.socks.trim());
                Task::done(super::Msg::Ask(Ask::HideIp(Box::new(next))))
            }
            Msg::Socks(s) => {
                self.socks = s;
                Task::none()
            }
            Msg::UseSocks => {
                let Some(d) = self.draft.as_ref() else { return Task::none() };
                let next = with_choice(d, IpChoice::Tor, false, self.socks.trim());
                Task::done(super::Msg::Ask(Ask::HideIp(Box::new(next))))
            }
            Msg::HostServer(id) => {
                self.host_pick = Some(id);
                self.checked = None;
                Task::none()
            }
            Msg::HostUrl(u) => {
                self.host_url = u;
                Task::none()
            }
            Msg::CheckRelay => {
                let (Some(id), url) = (self.host_server().and_then(|id| CommunityId::from_str(id).ok()), self.host_url.trim().to_string()) else {
                    return Task::none();
                };
                if url.is_empty() {
                    return Task::none();
                }
                self.checking = true;
                let engine = cx.engine.clone();
                Task::perform(async move { (url.clone(), engine.relay_check(id, &url).await) }, |(url, r)| m(Msg::RelayChecked(url, r)))
            }
            Msg::RelayChecked(url, r) => {
                self.checking = false;
                self.checked = Some((url, r));
                Task::none()
            }
            Msg::Publish => {
                let (Some(id), Some(_)) = (self.host_server().and_then(|id| CommunityId::from_str(id).ok()), self.passed()) else {
                    return Task::none();
                };
                let url = self.host_url.trim().to_string();
                let engine = cx.engine.clone();
                Task::perform(async move { engine.set_hosted_relays(id, vec![url]).await.map_err(err) }, |r| m(Msg::Published(r)))
            }
            Msg::Published(r) => match r {
                Ok(()) => toast("Published. Members of this server can use the relay."),
                Err(e) => fail(e),
            },
        }
    }
}

/// The line under Check my relay.
pub fn check_text(r: &Result<u64, String>) -> String {
    match r {
        Ok(ms) => format!("Reachable, checked by a member just now ({ms} ms)."),
        Err(reason) => format!("Not checked: {reason}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hide_ip_choice_sets_the_mode_and_keeps_the_rest() {
        let draft = NetworkSettings { relays: vec!["https://r.example/".into()], ..NetworkSettings::default() };
        let tor = with_choice(&draft, IpChoice::Tor, false, "127.0.0.1:9150");
        assert!(tor.hide_ip && tor.tor && !tor.tor_builtin());
        assert_eq!(tor.tor_socks, "127.0.0.1:9150");
        assert_eq!(tor.relays, draft.relays);
        let off = with_choice(&tor, IpChoice::Off, true, "");
        assert!(!off.hide_ip && !off.tor);
        assert_eq!(IpChoice::of(off.hide_ip, off.tor), IpChoice::Off);
    }

    #[test]
    fn the_host_server_is_the_one_picked_or_the_first() {
        let mut s = State { servers: vec![("a".into(), "A".into()), ("b".into(), "B".into())], ..State::default() };
        assert_eq!(s.host_server(), Some("a"));
        s.host_pick = Some("b".into());
        assert_eq!(s.host_server(), Some("b"));
        s.host_pick = Some("gone".into());
        assert_eq!(s.host_server(), Some("a"));
        s.host_url = "https://relay.example.org".into();
        s.checked = Some(("https://relay.example.org".into(), Ok(12)));
        assert_eq!(s.passed(), Some(12));
        s.host_url = "https://other.example.org".into();
        assert_eq!(s.passed(), None, "a pass counts only for the address checked");
        assert_eq!(check_text(&Ok(12)), "Reachable, checked by a member just now (12 ms).");
    }
}
