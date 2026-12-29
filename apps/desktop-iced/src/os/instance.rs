//! One copy of the default profile per user. The first launch listens on a local socket (a named pipe on Windows);
//! a second launch connects, hands over its `dissent://` links, waits for the first copy to confirm, and exits. The
//! first copy then brings its window forward and offers the links. Dev, custom and portable profiles never claim this:
//! they run beside the default profile, keep their own `.lock`, and take no links, as in the Tauri app.
//!
//! The profile's `.lock` file stays the authority on whether a profile is open; this only routes a second launch to
//! the window that is already there.
//!
//! The wire format is small and bounded: `DSN1`, a count byte (at most [`MAX_LINKS`]), then per link a big-endian
//! `u16` length (at most [`dissent_app::deep_link::MAX_LINK_BYTES`]) and its UTF-8 bytes. The first copy answers with
//! one [`ACK`] byte. Links are checked again with [`dissent_app::deep_link::accept`] on arrival.

use std::io::{self, Read, Write};
use std::path::Path;
use std::time::Duration;

use dissent_app::deep_link::{self, MAX_LINK_BYTES};
use iced::Subscription;
use interprocess::local_socket::prelude::*;
use interprocess::local_socket::{GenericNamespaced, ListenerOptions, Name, Stream};

use super::Inbox;

const MAGIC: &[u8; 4] = b"DSN1";
/// The first copy's answer once it has queued the links.
pub const ACK: u8 = 0x06;
/// The most links one launch hands over. More are dropped.
pub const MAX_LINKS: usize = 16;
/// How long either side waits on the other before giving up.
const TIMEOUT: Duration = Duration::from_secs(3);
/// Launches waiting for the app. More are dropped (their window focus is the same).
const QUEUE: usize = 16;

/// A launch the running copy should answer: bring the window forward and offer `links` (already accepted by
/// [`deep_link::accept`]). `links` is empty when a second launch had none.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Activation {
    pub links: Vec<String>,
}

/// What [`claim`] found.
pub enum Claim {
    /// This is the first copy. Keep it for the life of the app and subscribe to [`Primary::activations`].
    Primary(Primary),
    /// Another copy took the links and came forward. Exit now, without opening a window.
    Forwarded,
    /// Neither listening nor forwarding worked (the reason is logged). Start normally: the profile `.lock` still
    /// refuses a second copy, it just cannot hand its links over.
    Alone,
}

/// The first copy's end: activations from later launches, and this launch's own links.
#[derive(Clone)]
pub struct Primary {
    inbox: Inbox<Activation>,
}

impl Primary {
    /// Later launches, and this launch's own links (queued by [`claim`] when there were any). Keep it subscribed for
    /// the life of the app.
    pub fn activations(&self) -> Subscription<Activation> {
        self.inbox.subscription()
    }

    /// The queue [`Primary::activations`] reads, for other sources of links (macOS Apple Events).
    #[cfg(target_os = "macos")]
    pub fn inbox(&self) -> Inbox<Activation> {
        self.inbox.clone()
    }
}

/// Claims the default profile's single instance. Call it first thing in `run()`, before Iced starts, and only when
/// `dissent_app::profile::mode()` is `Mode::Default`. `args` are this process's arguments, program first.
pub fn claim(args: &[String]) -> Claim {
    let links = deep_link::links_in(args.iter().map(String::as_str));
    let Some(dir) = dissent_app::profile::default_dir() else {
        tracing::warn!("no data folder; single instance is off");
        return Claim::Alone;
    };
    claim_at(&socket_name(&dir), links)
}

fn claim_at(name: &str, links: Vec<String>) -> Claim {
    let name = match socket(name) {
        Ok(name) => name,
        Err(e) => {
            tracing::warn!(error = %e, "single instance is off");
            return Claim::Alone;
        }
    };
    match Stream::connect(name.borrow()) {
        Ok(stream) => match forward(stream, &links) {
            Ok(()) => return Claim::Forwarded,
            // A copy that accepts but does not answer is stuck. This launch starts, and the profile lock decides.
            Err(e) => {
                tracing::warn!(error = %e, "the running copy did not take the launch");
                return Claim::Alone;
            }
        },
        Err(e) => tracing::debug!(error = %e, "no running copy"),
    }
    // try_overwrite removes a socket file a crashed copy left behind (macOS); named pipes and Linux's abstract names
    // have none.
    let listener = match ListenerOptions::new().name(name).try_overwrite(true).create_sync() {
        Ok(listener) => listener,
        Err(e) => {
            tracing::warn!(error = %e, "could not listen for other launches");
            return Claim::Alone;
        }
    };
    let inbox = Inbox::new(QUEUE);
    if !links.is_empty() {
        inbox.push(Activation { links });
    }
    let queue = inbox.clone();
    let spawned = std::thread::Builder::new().name("single-instance".into()).spawn(move || serve(listener, queue));
    if let Err(e) = spawned {
        tracing::warn!(error = %e, "could not listen for other launches");
    }
    Claim::Primary(Primary { inbox })
}

/// The socket's name: one per user, from the default profile's folder, so two people on one machine each get theirs.
pub fn socket_name(default_dir: &Path) -> String {
    let hash = blake3::hash(default_dir.to_string_lossy().as_bytes());
    let hex: String = hash.as_bytes()[..8].iter().map(|b| format!("{b:02x}")).collect();
    format!("dissent-{hex}.sock")
}

fn socket(name: &str) -> io::Result<Name<'static>> {
    Ok(name.to_string().to_ns_name::<GenericNamespaced>()?.into_owned())
}

/// Sends the links and waits for the running copy's answer, for at most [`TIMEOUT`]. Named pipes have no read
/// timeout, so the exchange runs on a thread of its own; a copy that never answers leaves that thread blocked until
/// this process exits.
fn forward(stream: Stream, links: &[String]) -> io::Result<()> {
    let (done, result) = std::sync::mpsc::channel();
    let message = encode(links);
    std::thread::Builder::new().name("single-instance-forward".into()).spawn(move || {
        let _ = done.send(exchange(stream, &message));
    })?;
    result
        .recv_timeout(TIMEOUT)
        .unwrap_or_else(|_| Err(io::Error::new(io::ErrorKind::TimedOut, "the running copy did not answer")))
}

fn exchange(mut stream: Stream, message: &[u8]) -> io::Result<()> {
    stream.write_all(message)?;
    stream.flush()?;
    let mut ack = [0u8; 1];
    stream.read_exact(&mut ack)?;
    if ack[0] != ACK {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "unexpected answer"));
    }
    Ok(())
}

/// Connections read at once. A launch past this is dropped; its process times out and starts on its own.
const MAX_READING: usize = 4;

/// Accepts launches until the app exits. Each connection is read on a short-lived thread of its own (named pipes have
/// no read timeout), so one that stalls never holds up the next; at most [`MAX_READING`] are read at once.
fn serve(listener: interprocess::local_socket::Listener, queue: Inbox<Activation>) {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    let reading = Arc::new(AtomicUsize::new(0));
    for conn in listener.incoming() {
        let conn = match conn {
            Ok(conn) => conn,
            Err(e) => {
                tracing::debug!(error = %e, "a launch could not connect");
                continue;
            }
        };
        if reading.fetch_add(1, Ordering::SeqCst) >= MAX_READING {
            reading.fetch_sub(1, Ordering::SeqCst);
            tracing::debug!("too many launches at once; dropped one");
            continue;
        }
        let (queue, done) = (queue.clone(), reading.clone());
        let spawned = std::thread::Builder::new().name("single-instance-read".into()).spawn(move || {
            receive(conn, &queue);
            done.fetch_sub(1, Ordering::SeqCst);
        });
        if let Err(e) = spawned {
            reading.fetch_sub(1, Ordering::SeqCst);
            tracing::debug!(error = %e, "could not read a launch");
        }
    }
}

fn receive(mut conn: Stream, queue: &Inbox<Activation>) {
    // Unix sockets can time out; named pipes cannot, and rely on the reading cap.
    let _ = conn.set_recv_timeout(Some(TIMEOUT));
    let links = match decode(&mut conn) {
        Ok(links) => links,
        Err(e) => {
            tracing::debug!(error = %e, "ignored a malformed launch message");
            return;
        }
    };
    // Queued before the answer, so a launch that was answered has been taken.
    if !queue.push(Activation { links }) {
        tracing::debug!("launches are queued up; dropped one");
    }
    let _ = conn.write_all(&[ACK]);
    let _ = conn.flush();
}

/// The message a second launch sends: its acceptable links, at most [`MAX_LINKS`].
pub fn encode(links: &[String]) -> Vec<u8> {
    let links: Vec<&str> = links.iter().filter_map(|l| deep_link::accept(l).map(|_| l.as_str())).take(MAX_LINKS).collect();
    let mut out = Vec::with_capacity(5 + links.iter().map(|l| l.len() + 2).sum::<usize>());
    out.extend_from_slice(MAGIC);
    out.push(links.len() as u8);
    for link in links {
        out.extend_from_slice(&(link.len() as u16).to_be_bytes());
        out.extend_from_slice(link.as_bytes());
    }
    out
}

/// Reads one message. Refuses a wrong header, a count or length over the caps, and bytes that are not UTF-8; links
/// [`deep_link::accept`] refuses are left out.
pub fn decode(reader: &mut impl Read) -> io::Result<Vec<String>> {
    let bad = |what: &str| io::Error::new(io::ErrorKind::InvalidData, what.to_string());
    let mut header = [0u8; 5];
    reader.read_exact(&mut header)?;
    if &header[..4] != MAGIC {
        return Err(bad("not a Dissent launch"));
    }
    let count = header[4] as usize;
    if count > MAX_LINKS {
        return Err(bad("too many links"));
    }
    let mut links = Vec::with_capacity(count);
    for _ in 0..count {
        let mut len = [0u8; 2];
        reader.read_exact(&mut len)?;
        let len = u16::from_be_bytes(len) as usize;
        if len > MAX_LINK_BYTES {
            return Err(bad("link too long"));
        }
        let mut bytes = vec![0u8; len];
        reader.read_exact(&mut bytes)?;
        let text = String::from_utf8(bytes).map_err(|_| bad("link is not UTF-8"))?;
        links.extend(deep_link::accept(&text));
    }
    Ok(links)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn links_survive_the_trip() {
        let links = s(&["dissent://invite/abc", "DISSENT://contact/dsu1x"]);
        assert_eq!(decode(&mut encode(&links).as_slice()).unwrap(), links);
        assert!(decode(&mut encode(&[]).as_slice()).unwrap().is_empty(), "a launch with no links still activates");
    }

    #[test]
    fn only_dissent_links_are_sent_and_at_most_the_cap() {
        let mut links = s(&["https://example.com", "dissent://link/a\n"]);
        links.extend((0..40).map(|i| format!("dissent://invite/{i}")));
        let got = decode(&mut encode(&links).as_slice()).unwrap();
        assert_eq!(got.len(), MAX_LINKS);
        assert_eq!(got[0], "dissent://invite/0");
    }

    #[test]
    fn malformed_messages_are_refused() {
        assert!(decode(&mut &b"HTTP/1.1"[..]).is_err(), "wrong header");
        assert!(decode(&mut &b"DSN1"[..]).is_err(), "truncated header");
        assert!(decode(&mut &[b'D', b'S', b'N', b'1', MAX_LINKS as u8 + 1][..]).is_err(), "too many links");
        let mut long = b"DSN1\x01".to_vec();
        long.extend_from_slice(&((MAX_LINK_BYTES + 1) as u16).to_be_bytes());
        assert!(decode(&mut long.as_slice()).is_err(), "a link over the cap");
        let mut cut = encode(&s(&["dissent://invite/abc"]));
        cut.truncate(cut.len() - 1);
        assert!(decode(&mut cut.as_slice()).is_err(), "a cut-off link");
        let mut not_utf8 = b"DSN1\x01\x00\x02".to_vec();
        not_utf8.extend_from_slice(&[0xff, 0xfe]);
        assert!(decode(&mut not_utf8.as_slice()).is_err());
    }

    #[test]
    fn a_link_that_is_not_ours_is_dropped_on_arrival() {
        let mut msg = b"DSN1\x02".to_vec();
        for link in ["https://x.test/", "dissent://invite/ok"] {
            msg.extend_from_slice(&(link.len() as u16).to_be_bytes());
            msg.extend_from_slice(link.as_bytes());
        }
        assert_eq!(decode(&mut msg.as_slice()).unwrap(), s(&["dissent://invite/ok"]));
    }

    #[test]
    fn each_profile_folder_has_its_own_socket() {
        let a = socket_name(Path::new("/home/a/.local/share/chat.dissent.desktop"));
        let b = socket_name(Path::new("/home/b/.local/share/chat.dissent.desktop"));
        assert_ne!(a, b);
        assert_eq!(a, socket_name(Path::new("/home/a/.local/share/chat.dissent.desktop")), "stable across launches");
        assert!(a.starts_with("dissent-") && a.ends_with(".sock") && a.len() == "dissent-.sock".len() + 16);
    }

    /// A real socket under a test name: the first claim listens and gets its own links, a second forwards its links
    /// to it and is told to exit.
    #[test]
    fn a_second_launch_hands_its_links_to_the_first() {
        let name = format!("dissent-test-{}-{}.sock", std::process::id(), line!());
        let Claim::Primary(primary) = claim_at(&name, s(&["dissent://invite/first"])) else { panic!("first claim") };
        assert!(matches!(claim_at(&name, s(&["dissent://contact/second"])), Claim::Forwarded));
        assert!(matches!(claim_at(&name, Vec::new()), Claim::Forwarded), "a launch without links still forwards");
        let first = primary.inbox.next_blocking().unwrap();
        assert_eq!(first.links, s(&["dissent://invite/first"]), "this launch's own links come first");
        // Each launch is acknowledged only once it is queued, so both are there now.
        let mut later = vec![primary.inbox.next_blocking().unwrap().links, primary.inbox.next_blocking().unwrap().links];
        later.sort();
        assert_eq!(later, [Vec::new(), s(&["dissent://contact/second"])]);
    }
}
