//! A small map that keeps at most `cap` entries, evicting the least recently used. Sized for a handful of entries
//! (open conversations, server views), where a linear scan beats any hashing.

pub struct Lru<K, V> {
    cap: usize,
    /// Most recently used last.
    entries: Vec<(K, V)>,
}

impl<K: PartialEq, V> Lru<K, V> {
    pub fn new(cap: usize) -> Self {
        assert!(cap > 0);
        Self { cap, entries: Vec::with_capacity(cap) }
    }

    pub fn get(&self, key: &K) -> Option<&V> {
        self.entries.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }

    pub fn get_mut(&mut self, key: &K) -> Option<&mut V> {
        self.entries.iter_mut().find(|(k, _)| k == key).map(|(_, v)| v)
    }

    /// The entry for `key`, created with `make` if missing, and marked most recently used. Creating one past the
    /// cap drops the least recently used entry (and with it any read in flight for it).
    pub fn touch(&mut self, key: K, make: impl FnOnce() -> V) -> &mut V {
        let entry = match self.entries.iter().position(|(k, _)| *k == key) {
            Some(i) => self.entries.remove(i),
            None => {
                if self.entries.len() == self.cap {
                    self.entries.remove(0);
                }
                (key, make())
            }
        };
        self.entries.push(entry);
        &mut self.entries.last_mut().expect("just pushed").1
    }

    pub fn iter(&self) -> impl Iterator<Item = (&K, &V)> {
        self.entries.iter().map(|(k, v)| (k, v))
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = (&K, &mut V)> {
        self.entries.iter_mut().map(|(k, v)| (&*k, v))
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::Lru;

    #[test]
    fn never_grows_past_its_cap() {
        let mut lru = Lru::new(3);
        for i in 0..1000 {
            lru.touch(i, || i);
        }
        assert_eq!(lru.len(), 3);
        assert!(lru.get(&999).is_some() && lru.get(&996).is_none());
    }

    #[test]
    fn touching_keeps_an_entry_alive() {
        let mut lru = Lru::new(2);
        lru.touch("a", || 1);
        lru.touch("b", || 2);
        lru.touch("a", || 0);
        lru.touch("c", || 3);
        assert_eq!(lru.get(&"a"), Some(&1), "a was used last, b is the one evicted");
        assert!(lru.get(&"b").is_none());
    }
}
