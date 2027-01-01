//! Copies of an object and everything it leads to, to learn what changes in it.

use crate::memory::{Memory, graph_word, u64_at};
use std::collections::{BTreeMap, VecDeque};

/// How much to read of the object itself, and of others whose size is not known.
const ROOT: usize = 0x200;
const BLOCK: usize = 0x60;
/// A list at most this long is read whole.
const LONGEST_LIST: u64 = 0x2000;

/// A piece of memory, and where the pointer to it is.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Block {
    from: (u64, usize),
    bytes: Vec<u8>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Copy {
    root: u64,
    blocks: BTreeMap<u64, Block>,
}

impl Copy {
    /// Reads the object at `root` and up to `most` pieces it leads to, nearest first. `skip` tells by address and
    /// first word which not to follow.
    pub fn read(mem: &impl Memory, root: u64, most: usize, mut skip: impl FnMut(u64, u64) -> bool) -> Self {
        let mut blocks = BTreeMap::new();
        let mut queue = VecDeque::from([(root, (root, 0), ROOT)]);
        while let Some((at, from, size)) = queue.pop_front() {
            if blocks.len() >= most {
                break;
            }
            if blocks.contains_key(&at) {
                continue;
            }
            // It can end close to where the readable memory does.
            let Some(bytes) = [size, size / 2, 0x20].iter().find_map(|s| mem.bytes(at, *s)) else {
                continue;
            };
            if at != root && skip(at, u64_at(&bytes, 0).unwrap_or_default()) {
                continue;
            }
            let words: Vec<_> = bytes
                .as_chunks::<8>()
                .0
                .iter()
                .map(|w| u64::from_le_bytes(*w))
                .collect();
            for (i, to) in words.iter().enumerate().filter(|(_, w)| may_point(**w)) {
                // The start and the end of a list.
                let length = words.get(i + 1).and_then(|end| end.checked_sub(*to));
                let list = length.filter(|n| n % 4 == 0 && (BLOCK as u64..=LONGEST_LIST).contains(n));
                queue.push_back((*to, (at, 8 * i), list.map_or(BLOCK, |n| n as usize)));
            }
            blocks.insert(at, Block { from, bytes });
        }
        Self { root, blocks }
    }

    pub fn len(&self) -> usize {
        self.blocks.len()
    }

    pub fn is_empty(&self) -> bool {
        self.blocks.is_empty()
    }

    /// What is different from `old`, with a key for each: the address of a word, or that of a piece that is new or
    /// gone.
    pub fn changes_since(&self, old: &Self) -> Vec<(u64, String)> {
        let mut out = Vec::new();
        for (at, block) in &self.blocks {
            let Some(before) = old.blocks.get(at) else {
                out.push((*at, format!("new {}", self.describe(*at, block))));
                continue;
            };
            let (old_words, words) = (before.bytes.as_chunks::<8>().0, block.bytes.as_chunks::<8>().0);
            for (i, (old, new)) in old_words.iter().zip(words).enumerate().filter(|(_, (a, b))| a != b) {
                let [old, new] = [old, new].map(|w| show(u64::from_le_bytes(*w)));
                let change = format!("{}+{:#x}: {old} -> {new}", self.name(*at), 8 * i);
                out.push((*at + 8 * i as u64, change));
            }
            // Of a list that has grown or shrunk.
            if old_words.len() != words.len() {
                let change = format!(
                    "{} now has {:#x} bytes, before {:#x}",
                    self.name(*at),
                    block.bytes.len(),
                    before.bytes.len()
                );
                out.push((*at, change));
                if words.len() > old_words.len() {
                    out.push((*at, format!("  {}", self.describe(*at, block))));
                }
            }
        }
        let gone = old.blocks.keys().filter(|at| !self.blocks.contains_key(at));
        out.extend(gone.map(|at| (*at, format!("gone {}", self.name(*at)))));
        out
    }

    /// One line for each piece, with what it holds.
    pub fn lines(&self) -> Vec<String> {
        self.blocks
            .iter()
            .map(|(at, block)| self.describe(*at, block))
            .collect()
    }

    fn name(&self, at: u64) -> String {
        if at == self.root {
            "object".into()
        } else {
            format!("@{at:x}")
        }
    }

    fn describe(&self, at: u64, block: &Block) -> String {
        let words = block.bytes.as_chunks::<8>().0.iter().enumerate();
        let words = words.filter_map(|(i, w)| {
            let word = u64::from_le_bytes(*w);
            (word != 0).then(|| format!("{:x}={}", 8 * i, show(word)))
        });
        let (from, offset) = block.from;
        let words: Vec<_> = words.collect();
        format!(
            "{} at {}+{offset:#x}: {}",
            self.name(at),
            self.name(from),
            words.join(" ")
        )
    }
}

/// Whether this looks like the address of something the game has allocated.
fn may_point(word: u64) -> bool {
    word.is_multiple_of(8) && (0x1_0000..0x8000_0000_0000).contains(&word)
}

/// A word for the log, without what may be text.
fn show(word: u64) -> String {
    const HIGH: u64 = 0x1_0000_0000;
    if may_point(word) && word >= HIGH && word.to_le_bytes()[6..] == [0, 0] && !is_pair(word) {
        return format!("@{word:x}");
    }
    graph_word(word).unwrap_or_else(|| if word == 0 { "0".into() } else { "?".into() })
}

/// Whether this is more likely two small numbers than an address.
fn is_pair(word: u64) -> bool {
    word >> 32 < 0x100 && word as u32 <= 0xFFFF
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::fake::{BASE, FakeMemory};

    /// The object at 0 leads to a list at 0x400 and to a tree at 0x800, whose node leads back to its head.
    fn memory() -> FakeMemory {
        let mut m = FakeMemory::new(0x2000);
        m.put_i32(0x10, 7);
        m.put_ptr(0x20, 0x400);
        m.put_ptr(0x28, 0x400 + 0x80);
        m.put_ptr(0x40, 0x800);
        m.put_ptr(0x808, 0x900);
        m.put_ptr(0x908, 0x800);
        m.put_i32(0x91C, 128);
        m
    }

    fn read(m: &FakeMemory) -> Copy {
        Copy::read(m, BASE, 50, |_, _| false)
    }

    fn changes(old: &Copy, new: &Copy) -> Vec<String> {
        new.changes_since(old).into_iter().map(|c| c.1).collect()
    }

    #[test]
    fn follows_lists_and_trees() {
        let mut m = memory();
        let before = read(&m);
        assert!(changes(&before, &before).is_empty());
        assert_eq!(before.lines().len(), before.len());

        m.put_i32(0x10, 9);
        m.put_i32(0x478, 3);
        m.put_i32(0x91C, 0);
        let texts = changes(&before, &read(&m));
        assert_eq!(
            texts,
            [
                "object+0x10: 7:0 -> 9:0",
                "@10400+0x78: 0 -> 3:0",
                "@10900+0x18: 0:80 -> 0"
            ]
        );
    }

    #[test]
    fn notices_new_and_lost_pieces() {
        let mut m = memory();
        let before = read(&m);
        m.put_ptr(0x800, 0xA00);
        m.put_i32(0xA1C, 5);
        let after = read(&m);
        assert!(changes(&before, &after).contains(&"new @10a00 at @10800+0x0: 18=0:5".into()));
        assert!(changes(&after, &before).contains(&"gone @10a00".into()));
    }

    #[test]
    fn notices_a_list_that_grows() {
        let mut m = memory();
        let before = read(&m);
        m.put_ptr(0x28, 0x400 + 0x88);
        m.put_i32(0x480, 11);
        let texts = changes(&before, &read(&m));
        assert!(
            texts.iter().any(|t| t.starts_with("@10400 now has 0x88 bytes")),
            "{texts:?}"
        );
        assert!(texts.iter().any(|t| t.contains("80=b:0")), "{texts:?}");
    }

    #[test]
    fn stays_within_limits() {
        let m = memory();
        assert_eq!(Copy::read(&m, BASE, 2, |_, _| false).len(), 2);
        assert_eq!(Copy::read(&m, BASE, 50, |_, _| true).len(), 1, "only the object itself");
        assert!(Copy::read(&m, 0x10, 50, |_, _| false).is_empty());
    }

    #[test]
    fn hides_text() {
        assert_eq!(show(u64::from_le_bytes(*b"password")), "?");
        assert_eq!(show(0), "0");
        assert_eq!(show(0x0000_7FFF_1234_5678), "@7fff12345678");
        assert_eq!(show(0x0000_0001_0000_0008), "8:1");
    }
}
