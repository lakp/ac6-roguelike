//! Keeps logs readable: mutes chatty values and compresses long ID lists.

use std::cmp::Ordering;
use std::collections::HashMap;
use std::hash::Hash;

#[derive(Debug)]
pub struct Muter<K> {
    limit: u32,
    seen: HashMap<K, u32>,
}

impl<K: Eq + Hash> Muter<K> {
    pub fn new(limit: u32) -> Self {
        Self {
            limit,
            seen: HashMap::new(),
        }
    }

    /// Lets every value be logged again.
    pub fn reset(&mut self) {
        self.seen.clear();
    }

    /// What to add to the line about `key`, which says so if it is the last one. `None` if there is to be none.
    pub fn check(&mut self, key: K) -> Option<&'static str> {
        let n = self.seen.entry(key).or_default();
        *n = n.saturating_add(1);
        match (*n).cmp(&self.limit) {
            Ordering::Less => Some(""),
            Ordering::Equal => Some(" (muted from now on)"),
            Ordering::Greater => None,
        }
    }
}

/// `[1, 2, 3, 7]` becomes `1-3, 7`. Input must be ascending.
pub fn ranges(ids: &[u32]) -> String {
    let mut parts = Vec::new();
    for run in ids.chunk_by(|a, b| a + 1 == *b) {
        parts.push(match run {
            [one] => one.to_string(),
            [first, .., last] => format!("{first}-{last}"),
            [] => continue,
        });
    }
    parts.join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compresses_runs() {
        assert_eq!(ranges(&[1, 2, 3, 7, 9, 10]), "1-3, 7, 9-10");
        assert_eq!(ranges(&[]), "");
    }

    #[test]
    fn mutes_after_limit() {
        let mut m = Muter::new(2);
        let suffixes = [m.check(1), m.check(1), m.check(1)];
        assert_eq!(suffixes, [Some(""), Some(" (muted from now on)"), None]);
        assert_eq!(m.check(2), Some(""));
    }
}
