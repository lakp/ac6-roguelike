//! Looks up the game's texts, and replaces some of them.

use crate::hook;
use ac6rl_core::texts::{GROUPS, Key, LAST, Label};
use std::collections::{BTreeMap, BTreeSet};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

/// `const wchar_t* (MsgRepository*, int version, int group, int number)`. Returns null if there is none.
type LookUp = unsafe extern "system" fn(u64, u64, u64, u64) -> *const u16;

/// Gets one of the texts that were found, each time the game looks it up. Returns whether the game is to get
/// the replacement.
pub type Observer = Box<dyn Fn(&Label) -> bool + Send + Sync>;

struct Hook {
    original: LookUp,
    observer: Observer,
    replacement: Vec<u16>,
}

static HOOK: OnceLock<Hook> = OnceLock::new();
static FOUND: OnceLock<Found> = OnceLock::new();
/// The groups below 1024 that the game has got texts from: one bit for each.
static SEEN: [AtomicU64; 16] = [const { AtomicU64::new(0) }; 16];

/// What `find` came up with.
#[derive(Debug)]
pub struct Found {
    /// The groups it went through.
    pub groups: BTreeSet<i32>,
    /// How many texts they have.
    pub count: usize,
    /// Those about leaving a mission.
    pub labels: BTreeMap<Key, Label>,
}

/// Shows `observer` when the game looks up a text about leaving a mission.
///
/// # Safety
/// `address` must be that of the function described above.
pub unsafe fn install(address: u64, replacement: &str, observer: Observer) -> Result<(), String> {
    if HOOK.get().is_some() {
        return Err("already hooked".into());
    }
    let prepare = |original| {
        // SAFETY: the original has this signature.
        let original = unsafe { std::mem::transmute::<*const (), LookUp>(original) };
        let _ = HOOK.set(Hook {
            original,
            observer,
            replacement: replacement.encode_utf16().chain([0]).collect(),
        });
    };
    // SAFETY: the caller vouches for `address`.
    unsafe { hook::install(address, looked_up as *const (), prepare) }
}

/// Goes through all texts of menus, and of groups the game has used, for those about leaving a mission. Only
/// the first call does anything. Takes a moment.
///
/// # Safety
/// `repository` must be the game's `MsgRepository`, with its texts loaded.
pub unsafe fn find(repository: u64) -> Option<&'static Found> {
    let hook = HOOK.get().filter(|_| FOUND.get().is_none())?;
    let bits = |(i, word): (usize, &AtomicU64)| {
        let word = word.load(Relaxed);
        (0..64)
            .filter(move |bit| word >> bit & 1 != 0)
            .map(move |bit| 64 * i as i32 + bit)
    };
    let groups: BTreeSet<_> = SEEN.iter().enumerate().flat_map(bits).chain(GROUPS).collect();
    let mut labels = BTreeMap::new();
    let mut count = 0;
    for key in groups
        .iter()
        .flat_map(|group| (1..=LAST).map(move |number| (*group, number)))
    {
        // SAFETY: the caller vouches for the repository, and the function only reads it.
        let text = unsafe { (hook.original)(repository, 0, key.0 as u64, key.1 as u64) };
        // SAFETY: the game's texts end with a zero.
        if let Some(text) = unsafe { read(text) } {
            count += 1;
            labels.extend(Label::new(key, &text).map(|label| (key, label)));
        }
    }
    Some(FOUND.get_or_init(|| Found { groups, count, labels }))
}

/// The start of a text.
///
/// # Safety
/// `text` must be null or point to text that ends with a zero.
unsafe fn read(text: *const u16) -> Option<String> {
    const MOST: usize = 200;
    if text.is_null() {
        return None;
    }
    // SAFETY: reads no further than the zero.
    let units = (0..MOST).map(|i| unsafe { text.add(i).read_unaligned() });
    let units: Vec<_> = units.take_while(|u| *u != 0).collect();
    Some(String::from_utf16_lossy(&units))
}

unsafe extern "system" fn looked_up(repository: u64, version: u64, group: u64, number: u64) -> *const u16 {
    let Some(hook) = HOOK.get() else {
        return std::ptr::null();
    };
    // SAFETY: forwards the game's own arguments.
    let text = unsafe { (hook.original)(repository, version, group, number) };
    let replace = catch_unwind(AssertUnwindSafe(|| {
        let key = (group as i32, number as i32);
        if !text.is_null()
            && let Some(word) = usize::try_from(key.0).ok().and_then(|group| SEEN.get(group / 64))
        {
            word.fetch_or(1 << (key.0 % 64), Relaxed);
        }
        match FOUND.get().filter(|found| found.groups.contains(&key.0)) {
            Some(found) => found.labels.get(&key).is_some_and(|label| (hook.observer)(label)),
            None => {
                // SAFETY: the game's texts end with a zero.
                let label = unsafe { read(text) }.and_then(|text| Label::new(key, &text));
                label.is_some_and(|label| (hook.observer)(&label))
            }
        }
    }));
    match replace {
        Ok(true) => hook.replacement.as_ptr(),
        _ => text,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering::SeqCst};

    static LOOKED_UP: AtomicU64 = AtomicU64::new(0);
    static RENAME: AtomicBool = AtomicBool::new(false);
    static TEXTS: OnceLock<BTreeMap<Key, Vec<u16>>> = OnceLock::new();

    #[inline(never)]
    unsafe extern "system" fn look_up(repository: u64, version: u64, group: u64, number: u64) -> *const u16 {
        assert_eq!((repository, version), (7, 0));
        let text = TEXTS.get().and_then(|t| t.get(&(group as i32, number as i32)));
        text.map_or(std::ptr::null(), |t| t.as_ptr())
    }

    #[test]
    fn finds_and_replaces_texts() {
        let texts = [
            ((200, 21_000), "QUIT MISSION"),
            ((203, 5), "OK"),
            ((210, 9), "RETRY"),
            ((204, LAST), "Quit game?"),
        ];
        let texts = texts.map(|(key, text)| (key, text.encode_utf16().chain([0]).collect()));
        TEXTS.set(BTreeMap::from(texts)).unwrap();
        let look_up = std::hint::black_box(look_up as LookUp);
        let observer = |label: &Label| {
            LOOKED_UP.fetch_add(u64::from(label.key == (210, 9)), SeqCst);
            label.resets_run() && RENAME.load(SeqCst)
        };
        // SAFETY: the function has the right signature.
        unsafe { install(look_up as usize as u64, "RESET RUN", Box::new(observer)) }.unwrap();
        // SAFETY: as above, and its texts end with a zero.
        let shown = |group, number| unsafe { read(look_up(7, 0, group, number)) };
        assert_eq!(shown(200, 21_000).as_deref(), Some("QUIT MISSION"));

        assert_eq!(shown(203, 5).as_deref(), Some("OK"), "the game uses this group");
        // SAFETY: the function takes this as its repository.
        let found = unsafe { find(7) }.unwrap();
        assert_eq!(found.groups, BTreeSet::from([200, 202, 203, 204]));
        assert_eq!(found.count, 3);
        let labels: Vec<_> = found.labels.keys().copied().collect();
        assert_eq!(labels, [(200, 21_000), (204, LAST)]);
        assert_eq!(shown(200, 21_000).as_deref(), Some("QUIT MISSION"), "not yet");
        RENAME.store(true, SeqCst);
        assert_eq!(shown(200, 21_000).as_deref(), Some("RESET RUN"));
        assert_eq!(shown(204, LAST as u64).as_deref(), Some("Quit game?"));
        assert_eq!(shown(203, 5).as_deref(), Some("OK"));
        assert_eq!(shown(203, 6), None);
        assert_eq!(shown(210, 9).as_deref(), Some("RETRY"), "in a group not gone through");
        assert_eq!(LOOKED_UP.load(SeqCst), 1);
    }
}
