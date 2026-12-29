//! The engine's event stream as an Iced subscription.
//!
//! The subscription is keyed by the engine's generation: when the engine restarts (identity import, network change)
//! the key changes, Iced drops the old stream with its broadcast receiver, and a new one starts on the new engine.
//! Nothing keeps a dead receiver alive.

use std::hash::{Hash, Hasher};

use dissent_core::{Engine, EngineEvent};
use iced::futures::stream::{self, Stream};
use iced::Subscription;
use tokio::sync::broadcast::error::RecvError;

/// One item of the stream.
#[derive(Clone, Debug)]
pub enum Bridge {
    Event(Box<EngineEvent>),
    /// The receiver fell behind and events were lost: the store must reread everything.
    Lagged,
}

struct Key {
    generation: u64,
    engine: Engine,
}

impl Hash for Key {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.generation.hash(state);
    }
}

pub fn events(engine: &Engine, generation: u64) -> Subscription<Bridge> {
    Subscription::run_with(Key { generation, engine: engine.clone() }, stream)
}

fn stream(key: &Key) -> impl Stream<Item = Bridge> + use<> {
    let rx = key.engine.subscribe();
    stream::unfold(rx, |mut rx| async move {
        match rx.recv().await {
            Ok(event) => Some((Bridge::Event(Box::new(event)), rx)),
            Err(RecvError::Lagged(n)) => {
                tracing::warn!(missed = n, "engine events lagged");
                Some((Bridge::Lagged, rx))
            }
            // The engine shut down: the stream ends, and the next generation brings a new one.
            Err(RecvError::Closed) => None,
        }
    })
}
