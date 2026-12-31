//! Byte patterns with wildcards, e.g. `48 8B 05 ?? ?? ?? ??`.

#[derive(Clone, Debug)]
pub struct Pattern {
    bytes: Vec<Option<u8>>,
    /// Longest run without wildcards, searched for first.
    anchor: Vec<u8>,
    anchor_at: usize,
}

impl Pattern {
    /// Returns `None` if the text is malformed or all wildcards.
    pub fn parse(text: &str) -> Option<Self> {
        let bytes = text
            .split_whitespace()
            .map(|t| match t {
                "?" | "??" => Some(None),
                _ => u8::from_str_radix(t, 16).ok().map(Some),
            })
            .collect::<Option<Vec<_>>>()?;
        let (mut best, mut start) = (0..0, 0);
        for i in 0..=bytes.len() {
            if i == bytes.len() || bytes[i].is_none() {
                if i - start > best.len() {
                    best = start..i;
                }
                start = i + 1;
            }
        }
        if best.is_empty() {
            return None;
        }
        let anchor = bytes[best.clone()].iter().flatten().copied().collect();
        Some(Self {
            bytes,
            anchor,
            anchor_at: best.start,
        })
    }

    /// Offsets of every match in `data`.
    pub fn find_all(&self, data: &[u8]) -> Vec<usize> {
        memchr::memmem::Finder::new(&self.anchor)
            .find_overlapping(data)
            .filter_map(|hit| hit.checked_sub(self.anchor_at))
            .filter(|&at| {
                data.get(at..at + self.bytes.len())
                    .is_some_and(|w| w.iter().zip(&self.bytes).all(|(b, p)| p.is_none_or(|p| p == *b)))
            })
            .collect()
    }
}

trait FindOverlapping {
    fn find_overlapping<'a>(&'a self, data: &'a [u8]) -> impl Iterator<Item = usize> + 'a;
}

impl FindOverlapping for memchr::memmem::Finder<'_> {
    fn find_overlapping<'a>(&'a self, data: &'a [u8]) -> impl Iterator<Item = usize> + 'a {
        let mut from = 0;
        std::iter::from_fn(move || {
            let hit = from + self.find(data.get(from..)?)?;
            from = hit + 1;
            Some(hit)
        })
    }
}

/// Target of a 32-bit relative operand at `operand_at` whose instruction ends at `end`.
pub fn relative_target(data: &[u8], operand_at: usize, end: usize) -> Option<i64> {
    let rel = i32::from_le_bytes(data.get(operand_at..operand_at + 4)?.try_into().ok()?);
    Some(end as i64 + i64::from(rel))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_wildcard_and_overlapping_matches() {
        let p = Pattern::parse("?? 01 01 ??").unwrap();
        assert_eq!(p.find_all(&[9, 1, 1, 1, 7]), [0, 1]);
        assert_eq!(p.find_all(&[1, 1, 7]), Vec::<usize>::new());
    }

    #[test]
    fn rejects_bad_patterns() {
        assert!(Pattern::parse("?? ??").is_none());
        assert!(Pattern::parse("4G").is_none());
        assert!(Pattern::parse("").is_none());
    }

    #[test]
    fn resolves_backward_relative_call() {
        let code = [0xE8, 0xFB, 0xFF, 0xFF, 0xFF];
        assert_eq!(relative_target(&code, 1, 5), Some(0));
    }
}
