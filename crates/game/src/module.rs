//! The game executable: address range, code sections and version.

use crate::process::Process;
use ac6rl_core::memory::Memory;
use std::ops::Range;
use std::path::PathBuf;
use windows_sys::Win32::Storage::FileSystem::{
    GetFileVersionInfoSizeW, GetFileVersionInfoW, VS_FIXEDFILEINFO, VerQueryValueW,
};
use windows_sys::Win32::System::LibraryLoader::{
    GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT, GetModuleFileNameW,
    GetModuleHandleExW, GetModuleHandleW,
};

const EXECUTABLE: u32 = 0x2000_0000;

#[derive(Clone, Debug)]
pub struct GameModule {
    pub base: u64,
    pub size: u64,
    pub code: Vec<Range<u64>>,
    /// The other sections.
    pub data: Vec<Range<u64>>,
}

impl GameModule {
    /// The process's main executable.
    pub fn current() -> Option<Self> {
        // SAFETY: a null name asks for the main executable.
        let base = unsafe { GetModuleHandleW(std::ptr::null()) } as u64;
        let mem = Process;
        let nt = base + u64::try_from(mem.i32(base + 0x3C)?).ok()?;
        let header = mem.bytes(nt, 0x108)?;
        let u16_at = |o: usize| u16::from_le_bytes([header[o], header[o + 1]]);
        let u32_at = |b: &[u8], o: usize| u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);
        let headers = nt + 0x18 + u64::from(u16_at(0x14));
        let table = mem.bytes(headers, usize::from(u16_at(0x06)) * 0x28)?;
        let sections = |executable: bool| {
            let wanted = table
                .as_chunks::<0x28>()
                .0
                .iter()
                .filter(move |s| (u32_at(*s, 0x24) & EXECUTABLE != 0) == executable);
            let ranges = wanted.map(|s| {
                let start = base + u64::from(u32_at(s, 0x0C));
                start..start + u64::from(u32_at(s, 0x08))
            });
            ranges.collect()
        };
        Some(Self {
            base,
            size: u32_at(&header, 0x50).into(),
            code: sections(true),
            data: sections(false),
        })
    }

    pub fn is_code(&self, addr: u64) -> bool {
        self.code.iter().any(|r| r.contains(&addr))
    }

    pub fn contains(&self, addr: u64) -> bool {
        (self.base..self.base + self.size).contains(&addr)
    }

    /// Copies a section, leaving unreadable pages as zeroes.
    pub fn copy(section: &Range<u64>) -> Vec<u8> {
        const CHUNK: usize = 0x10_0000;
        const PAGE: usize = 0x1000;
        let mut bytes = vec![0; (section.end - section.start) as usize];
        for (i, chunk) in bytes.chunks_mut(CHUNK).enumerate() {
            let at = section.start + (i * CHUNK) as u64;
            if !Process.read(at, chunk) {
                for (j, page) in chunk.chunks_mut(PAGE).enumerate() {
                    Process.read(at + (j * PAGE) as u64, page);
                }
            }
        }
        bytes
    }

    /// Address relative to the module base, which is stable between runs.
    pub fn rva(&self, addr: u64) -> u64 {
        addr.wrapping_sub(self.base)
    }
}

impl GameModule {
    /// The class of an object, from the type information next to its table of functions.
    pub fn class_of(&self, object: u64) -> Option<String> {
        const LONGEST: usize = 0x100;
        let table = Process.ptr(object).filter(|t| self.contains(*t))?;
        let locator = Process
            .ptr(table - 8)
            .filter(|l| self.contains(*l) && Process.i32(*l) == Some(1))?;
        let descriptor = self.base + u64::from(Process.i32(locator + 0xC)? as u32);
        let name = Process
            .bytes(descriptor + 0x10, LONGEST)
            .filter(|n| n.starts_with(b".?A"))?;
        let end = name.iter().position(|b| *b == 0)?;
        Some(String::from_utf8_lossy(&name[4..end]).into_owned())
    }
}

fn file_name_of(module: windows_sys::Win32::Foundation::HMODULE) -> Option<Vec<u16>> {
    let mut buf = vec![0u16; 32768];
    // SAFETY: `buf` is valid for its length.
    let len = unsafe { GetModuleFileNameW(module, buf.as_mut_ptr(), buf.len() as u32) } as usize;
    if len == 0 || len >= buf.len() {
        return None;
    }
    buf.truncate(len + 1); // keep the terminator
    Some(buf)
}

/// File version of the game executable, e.g. "1.9.1.0".
pub fn game_version() -> Option<String> {
    let path = file_name_of(std::ptr::null_mut())?;
    // SAFETY: `path` is null-terminated, `data` has the size the API asked for, and
    // `info` points into `data`, which outlives its use.
    unsafe {
        let size = GetFileVersionInfoSizeW(path.as_ptr(), std::ptr::null_mut());
        if size == 0 {
            return None;
        }
        let mut data = vec![0u8; size as usize];
        if GetFileVersionInfoW(path.as_ptr(), 0, size, data.as_mut_ptr().cast()) == 0 {
            return None;
        }
        let (mut info, mut len) = (std::ptr::null_mut(), 0);
        let root = [u16::from(b'\\'), 0];
        if VerQueryValueW(data.as_ptr().cast(), root.as_ptr(), &mut info, &mut len) == 0
            || (len as usize) < size_of::<VS_FIXEDFILEINFO>()
        {
            return None;
        }
        let v = info.cast::<VS_FIXEDFILEINFO>().read_unaligned();
        let (ms, ls) = (v.dwFileVersionMS, v.dwFileVersionLS);
        Some(format!("{}.{}.{}.{}", ms >> 16, ms & 0xFFFF, ls >> 16, ls & 0xFFFF))
    }
}

/// Folder containing the DLL this code is part of.
pub fn own_directory() -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    let mut module = std::ptr::null_mut();
    // SAFETY: with FROM_ADDRESS the "name" is any address inside the module.
    let ok = unsafe {
        GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            (own_directory as fn() -> Option<PathBuf>) as *const u16,
            &mut module,
        )
    };
    if ok == 0 {
        return None;
    }
    let name = file_name_of(module)?;
    let path = PathBuf::from(std::ffi::OsString::from_wide(&name[..name.len() - 1]));
    path.parent().map(Into::into)
}
