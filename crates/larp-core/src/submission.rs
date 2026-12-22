//! What a submission of the title's (`larp_gpu` `queue`, its
//! `ExecuteCommandLists`) does first, before any of its lists reaches the
//! card: the front end copies there what it left of the title's finished
//! bytes. (Here and not in the graphics crate: more functions there move its
//! others between code units, and the recorded profile no longer fits them.)

use std::sync::OnceLock;

static FIRST: OnceLock<fn()> = OnceLock::new();

/// Sets what every submission calls first.
pub fn first(call: fn()) {
    let _ = FIRST.set(call);
}

/// Whether submissions call something first.
pub fn has_first() -> bool {
    FIRST.get().is_some()
}

/// A submission begins.
#[inline(never)]
pub fn begin() {
    if let Some(call) = FIRST.get() {
        call();
    }
}
