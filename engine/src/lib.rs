//! The mail engine: `store` keeps every mail on disk, `index` answers what a list shows, `words` and `query` answer a search,
//! and `people` suggests whom to write to. `ask` reads a search that is written as a sentence. `sync` keeps all of it the same as Gmail, with `changes` for what the person did and `outbox`
//! for what they sent. `worker` runs that for all accounts at once, and `google` signs in.
pub mod apart;
pub mod ask;
pub mod bits;
pub mod bring;
pub mod changes;
pub mod cited;
pub mod code;
pub mod compose;
pub mod doubt;
pub mod draft;
pub mod face;
pub mod first;
pub mod google;
mod hash;
pub mod guard;
pub mod heights;
pub mod imap;
pub mod index;
pub mod inside;
pub mod invite;
pub mod leave;
pub mod line;
pub mod logo;
pub mod message;
pub mod microsoft;
pub mod mime;
pub mod names;
pub mod outbox;
pub mod page;
pub mod people;
pub mod place;
pub mod query;
pub mod rich;
pub mod rule;
pub mod runs;
pub mod store;
pub mod sync;
pub mod text;
pub mod update;
pub mod when;
pub mod words;
pub mod worker;

/// How much the person waits for what a thread does. macOS goes by it when it shares out the cores: the fast ones are for what somebody waits
/// for, and the thrifty ones save the battery with all the rest.
#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum Haste {
    /// The window waits for it.
    Now = 0x21,
    /// The person asked for it.
    Soon = 0x19,
    /// Nobody waits for it.
    Later = 0x11,
}

/// From here on the thread that calls this works with such haste.
pub fn haste(haste: Haste) {
    #[cfg(target_vendor = "apple")]
    {
        unsafe extern "C" {
            fn pthread_set_qos_class_self_np(class: u32, below: i32) -> i32;
        }
        // SAFETY: a thread may choose for itself at any time. The numbers are the ones of Apple's `sys/qos.h`.
        unsafe { pthread_set_qos_class_self_np(haste as u32, 0) };
    }
    #[cfg(not(target_vendor = "apple"))]
    let _ = haste;
}

/// Hands memory that nobody uses any more back to the system. Without this it stays with the program, and the peak of a busy minute would
/// count as in use for the rest of the day.
pub fn give_back() {
    #[cfg(target_vendor = "apple")]
    {
        unsafe extern "C" {
            fn malloc_zone_pressure_relief(zone: *mut libc::c_void, goal: usize) -> usize;
        }
        // SAFETY: no zone and no goal mean: everything, in all zones. It may be called at any time.
        unsafe { malloc_zone_pressure_relief(std::ptr::null_mut(), 0) };
    }
    #[cfg(target_env = "gnu")]
    // SAFETY: it may be called at any time.
    unsafe {
        libc::malloc_trim(0);
    }
}
