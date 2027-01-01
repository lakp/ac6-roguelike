//! Keeps logs readable: mutes chatty values and compresses long ID lists.

use std::collections::HashMap;
use std::hash::Hash;

#[derive(Debug)]
pub struct Muter<K> {
    limit: u32,
    seen: HashMap<K, u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Log,
    /// Log this one and say that it is the last.
    LogLast,
    Skip,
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

    pub fn check(&mut self, key: K) -> Verdict {
        let n = self.seen.entry(key).or_default();
        *n = n.saturating_add(1);
        match (*n).cmp(&self.limit) {
            std::cmp::Ordering::Less => Verdict::Log,
            std::cmp::Ordering::Equal => Verdict::LogLast,
            std::cmp::Ordering::Greater => Verdict::Skip,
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
        assert_eq!(
            [m.check(1), m.check(1), m.check(1)],
            [Verdict::Log, Verdict::LogLast, Verdict::Skip]
        );
        assert_eq!(m.check(2), Verdict::Log);
    }
}
