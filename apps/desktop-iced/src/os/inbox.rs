//! Moving OS events from the threads that receive them into Iced subscriptions.
//!
//! [`Inbox`] is a bounded channel whose receiving end is a subscription: threads the app starts (the single-instance
//! listener, notification waits) send into it. [`forward`] runs a blocking receive (the crossbeam channels of
//! tray-icon, muda and global-hotkey) on a thread of its own and yields what it returns; the thread ends when the
//! stream is dropped and its next item cannot be delivered, or when the app exits.

use std::hash::{Hash, Hasher};
use std::sync::Arc;

use iced::futures::channel::mpsc;
use iced::futures::stream::{self, Stream, StreamExt};
use iced::Subscription;
use tokio::sync::Mutex;

/// A bounded queue of OS events, read by one subscription. Clones share the queue, and every clone sends through
/// the same sender, so the bound holds however many threads push.
pub struct Inbox<T> {
    tx: Arc<std::sync::Mutex<mpsc::Sender<T>>>,
    rx: Arc<Mutex<mpsc::Receiver<T>>>,
}

impl<T> Clone for Inbox<T> {
    fn clone(&self) -> Self {
        Self { tx: self.tx.clone(), rx: self.rx.clone() }
    }
}

impl<T: Send + 'static> Inbox<T> {
    /// A queue holding about `capacity` waiting items. Items beyond that are dropped by [`Inbox::push`], so a stalled
    /// app never makes an OS thread block or the queue grow without bound.
    pub fn new(capacity: usize) -> Self {
        let (tx, rx) = mpsc::channel(capacity);
        Self { tx: Arc::new(std::sync::Mutex::new(tx)), rx: Arc::new(Mutex::new(rx)) }
    }

    /// Queues `item`. Returns false when the queue is full and the item was dropped.
    pub fn push(&self, item: T) -> bool {
        self.tx.lock().unwrap_or_else(|e| e.into_inner()).try_send(item).is_ok()
    }

    /// The queued items, in order. Dropping the subscription and adding it again carries on where it left off, and
    /// items that arrive in between wait in the queue.
    pub fn subscription(&self) -> Subscription<T> {
        Subscription::run_with(Key(self.rx.clone()), read::<T>)
    }

    /// The next queued item, waiting for it. For tests, which have no Iced runtime.
    #[cfg(test)]
    pub(crate) fn next_blocking(&self) -> Option<T> {
        iced::futures::executor::block_on(async { self.rx.lock().await.next().await })
    }
}

struct Key<T>(Arc<Mutex<mpsc::Receiver<T>>>);

impl<T> Hash for Key<T> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        (Arc::as_ptr(&self.0) as *const () as usize).hash(state);
    }
}

fn read<T: Send + 'static>(key: &Key<T>) -> impl Stream<Item = T> + use<T> {
    stream::unfold(key.0.clone(), |rx| async move {
        let next = rx.lock().await.next().await;
        next.map(|item| (item, rx))
    })
}

/// Runs `next` on a thread named `name` and yields each item it returns, until it returns `None` or the stream is
/// dropped. `next` blocks; it is never called on the UI thread. When the app is slower than the OS, items beyond
/// `capacity` are dropped rather than queued without bound.
pub(crate) fn forward<T: Send + 'static>(
    name: &str,
    capacity: usize,
    mut next: impl FnMut() -> Option<T> + Send + 'static,
) -> mpsc::Receiver<T> {
    let (mut tx, rx) = mpsc::channel(capacity);
    let spawned = std::thread::Builder::new().name(name.to_string()).spawn(move || {
        while let Some(item) = next() {
            if let Err(e) = tx.try_send(item) {
                if e.is_disconnected() {
                    break;
                }
            }
        }
    });
    if let Err(e) = spawned {
        tracing::warn!(error = %e, name, "could not start an OS event thread");
    }
    rx
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::futures::executor::block_on;

    #[test]
    fn a_full_inbox_drops_instead_of_blocking() {
        let inbox = Inbox::new(1);
        let clone = inbox.clone();
        let pushed = (0..10).filter(|i| if i % 2 == 0 { inbox.push(*i) } else { clone.push(*i) }).count();
        assert!(pushed <= 2, "the bound holds across clones, {pushed} were queued");
        let mut rx = inbox.rx.try_lock().unwrap();
        assert_eq!(rx.try_recv().ok(), Some(0), "the first item is kept");
    }

    #[test]
    fn forwarded_items_arrive_in_order_and_the_thread_ends_with_its_source() {
        let mut items = vec![3, 2, 1];
        let rx = forward("test-forward", 8, move || items.pop());
        let got: Vec<i32> = block_on(rx.collect());
        assert_eq!(got, [1, 2, 3]);
    }

    #[test]
    fn the_inbox_stream_reads_what_threads_send() {
        let inbox = Inbox::new(4);
        let sender = inbox.clone();
        std::thread::spawn(move || {
            assert!(sender.push("a"));
            assert!(sender.push("b"));
        })
        .join()
        .unwrap();
        let key = Key(inbox.rx.clone());
        let got: Vec<&str> = block_on(read(&key).take(2).collect());
        assert_eq!(got, ["a", "b"]);
    }
}
