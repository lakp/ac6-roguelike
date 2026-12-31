//! Follows pointers from an object, to record data whose layout is not known yet.

use crate::memory::{Memory, u64_at};
use std::collections::{BTreeMap, VecDeque};

pub const BLOCK: u64 = 0x100;

#[derive(Clone, Debug, Default)]
pub struct Block {
    pub bytes: Vec<u8>,
    /// The block that first led here. A root is its own parent.
    pub parent: u64,
}

/// Memory reachable from `roots`, in aligned blocks, nearest first, until `max_blocks` are read.
/// Each pointer brings in the block it points into and the next one.
pub fn reachable(
    mem: &impl Memory,
    roots: &[u64],
    max_blocks: usize,
    ignore: impl Fn(u64) -> bool,
) -> BTreeMap<u64, Block> {
    let align = |a: u64| a / BLOCK * BLOCK;
    let mut found: BTreeMap<u64, Block> = BTreeMap::new();
    let mut unreadable = std::collections::BTreeSet::new();
    let mut queue: VecDeque<_> = roots.iter().map(|r| (align(*r), align(*r))).collect();
    while let Some((start, parent)) = queue.pop_front() {
        for at in [start, start + BLOCK] {
            if found.contains_key(&at) || unreadable.contains(&at) {
                continue;
            }
            if found.len() >= max_blocks {
                return found;
            }
            let Some(bytes) = mem.bytes(at, BLOCK as usize) else {
                unreadable.insert(at);
                continue;
            };
            for i in (0..BLOCK as usize).step_by(8) {
                let Some(p) = u64_at(&bytes, i) else { continue };
                if (0x1_0000..0x7FFF_FFFF_0000).contains(&p) && !ignore(p) && !found.contains_key(&align(p)) {
                    queue.push_back((align(p), at));
                }
            }
            found.insert(at, Block { bytes, parent });
        }
    }
    found
}

/// Names of maps, like `m01_02_60_00`, in UTF-16 text.
pub fn map_names(bytes: &[u8]) -> Vec<String> {
    const LEN: usize = 12;
    let is_name = |s: &str| {
        s.bytes().zip(b"m00_00_00_00").all(|(c, like)| match like {
            b'0' => c.is_ascii_digit(),
            _ => c == *like,
        })
    };
    (0..bytes.len().saturating_sub(2 * LEN - 1))
        .step_by(2)
        .filter(|i| bytes[*i] == b'm')
        .filter_map(|i| {
            let text = bytes[i..i + 2 * LEN].as_chunks::<2>().0;
            let name: String = text
                .iter()
                .map(|c| if c[1] == 0 { char::from(c[0]) } else { '?' })
                .collect();
            is_name(&name).then_some(name)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::fake::{BASE, FakeMemory};

    #[test]
    fn follows_pointers_nearest_first() {
        let mut m = FakeMemory::new(0x2000);
        m.put_ptr(0x10, 0x810);
        m.put_ptr(0x808, 0x1008);
        m.put_ptr(0x1010, 0x10); // back to the start
        m.put(0x20, &0xDEAD_0000u64.to_le_bytes());
        let all = reachable(&m, &[BASE], 100, |_| false);
        let keys: Vec<_> = all.keys().map(|a| a - BASE).collect();
        assert_eq!(keys, [0, 0x100, 0x800, 0x900, 0x1000, 0x1100]);
        assert_eq!(all[&(BASE + 0x1000)].parent, BASE + 0x800);
        assert_eq!(reachable(&m, &[BASE], 3, |_| false).len(), 3);
        assert_eq!(reachable(&m, &[BASE], 100, |p| p == BASE + 0x810).len(), 2);
    }

    #[test]
    fn finds_map_names() {
        let utf16 = |s: &str| s.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<_>>();
        assert_eq!(map_names(&utf16("map:/m01_02_60_00.esd")), ["m01_02_60_00"]);
        assert!(map_names(&utf16("m01_02_6x_00 m01_02")).is_empty());
    }
}
