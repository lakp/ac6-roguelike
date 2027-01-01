//! Fallible reads from an address space.

pub trait Memory {
    /// Fills `buf` from `addr`. Returns false, without faulting, if any byte is unreadable.
    fn read(&self, addr: u64, buf: &mut [u8]) -> bool;

    fn bytes(&self, addr: u64, len: usize) -> Option<Vec<u8>> {
        let mut buf = vec![0; len];
        self.read(addr, &mut buf).then_some(buf)
    }

    fn u8(&self, addr: u64) -> Option<u8> {
        let mut b = [0; 1];
        self.read(addr, &mut b).then(|| b[0])
    }

    fn i32(&self, addr: u64) -> Option<i32> {
        let mut b = [0; 4];
        self.read(addr, &mut b).then(|| i32::from_le_bytes(b))
    }

    fn u64(&self, addr: u64) -> Option<u64> {
        let mut b = [0; 8];
        self.read(addr, &mut b).then(|| u64::from_le_bytes(b))
    }

    /// Reads a pointer, treating null as missing.
    fn ptr(&self, addr: u64) -> Option<u64> {
        self.u64(addr).filter(|&p| p != 0)
    }
}

/// Two numbers of 32 bits for a log, or `None` if there is nothing to show: both are 0, or may be text.
#[cfg(feature = "diagnostics")]
pub fn graph_word(word: u64) -> Option<String> {
    let bytes = word.to_le_bytes();
    let printable = |b: &u8| (0x20..0x7F).contains(b);
    let narrow = |half: &[u8]| half.iter().all(printable);
    let wide = |half: &[u8]| half.chunks(2).all(|c| c[0] != 0 && (c[1] != 0 || printable(&c[0])));
    let (low, high) = bytes.split_at(4);
    let hidden = |half: &[u8]| narrow(half) || wide(half);
    let show = |half: &[u8]| match hidden(half) {
        true => "?".into(),
        false => format!("{:x}", u32_at(half, 0).unwrap_or_default()),
    };
    let nothing = |half: &[u8]| half == [0; 4] || hidden(half);
    (!(nothing(low) && nothing(high))).then(|| format!("{}:{}", show(low), show(high)))
}

pub(crate) fn u32_at(b: &[u8], off: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(off..off + 4)?.try_into().ok()?))
}

pub(crate) fn u64_at(b: &[u8], off: usize) -> Option<u64> {
    Some(u64::from_le_bytes(b.get(off..off + 8)?.try_into().ok()?))
}

#[cfg(all(test, feature = "diagnostics"))]
mod tests {
    use super::graph_word;

    #[test]
    fn shows_numbers_but_no_text() {
        let word = |bytes: &[u8; 8]| graph_word(u64::from_le_bytes(*bytes));
        assert_eq!(graph_word(0), None);
        assert_eq!(graph_word(0x0001_0000_0000_0102).as_deref(), Some("102:10000"));
        assert_eq!(word(b"password"), None);
        assert_eq!(word(b"s\0t\0e\0v\0"), None);
        assert_eq!(word(b"e\0v\0\x01\0\0\0").as_deref(), Some("?:1"));
        assert_eq!(word(b"\x42\x30\x44\x30\0\0\0\0"), None, "other scripts");
    }
}

#[cfg(test)]
pub(crate) mod fake {
    use super::Memory;

    /// One readable region starting at `BASE`; everything else is unmapped.
    pub struct FakeMemory(pub Vec<u8>);
    pub const BASE: u64 = 0x10000;

    impl FakeMemory {
        pub fn new(len: usize) -> Self {
            Self(vec![0; len])
        }
        pub fn put(&mut self, off: usize, data: &[u8]) {
            self.0[off..off + data.len()].copy_from_slice(data);
        }
        pub fn put_i32(&mut self, off: usize, v: i32) {
            self.put(off, &v.to_le_bytes());
        }
        /// Stores a pointer to another offset in this region.
        pub fn put_ptr(&mut self, off: usize, target: usize) {
            self.put(off, &(BASE + target as u64).to_le_bytes());
        }
    }

    impl Memory for FakeMemory {
        fn read(&self, addr: u64, buf: &mut [u8]) -> bool {
            let Some(start) = addr.checked_sub(BASE) else {
                return false;
            };
            let start = start as usize;
            match start.checked_add(buf.len()).and_then(|end| self.0.get(start..end)) {
                Some(src) => {
                    buf.copy_from_slice(src);
                    true
                }
                None => false,
            }
        }
    }
}
