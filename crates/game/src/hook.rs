//! Replaces functions of the game.

use retour::RawDetour;

/// Makes calls to the function at `address` go to `replacement`, for the life of the process.
/// `prepare` gets the address at which the original can still be called, before the first call.
///
/// # Safety
/// `address` must be the start of a function, and `replacement` that of one that can take its
/// place.
pub unsafe fn install(address: u64, replacement: *const (), prepare: impl FnOnce(*const ())) -> Result<(), String> {
    // SAFETY: the caller vouches for both functions.
    let detour = unsafe { RawDetour::new(address as *const (), replacement) }.map_err(|e| e.to_string())?;
    prepare(std::ptr::from_ref(detour.trampoline()));
    // SAFETY: as above, and `replacement` has what it needs.
    unsafe { detour.enable() }.map_err(|e| e.to_string())?;
    std::mem::forget(detour);
    Ok(())
}
