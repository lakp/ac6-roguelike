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

pub(crate) fn u32_at(b: &[u8], off: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(off..off + 4)?.try_into().ok()?))
}

pub(crate) fn u64_at(b: &[u8], off: usize) -> Option<u64> {
    Some(u64::from_le_bytes(b.get(off..off + 8)?.try_into().ok()?))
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
