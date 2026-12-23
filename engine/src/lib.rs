//! The mail engine: `store` keeps every mail on disk, `index` answers what a list shows, `words` and `query` answer a search,
//! and `people` suggests whom to write to. `sync` keeps all of it the same as Gmail, with `changes` for what the person did and `outbox`
//! for what they sent. `worker` runs that for all accounts at once, and `google` signs in.
pub mod bits;
pub mod bring;
pub mod changes;
pub mod code;
pub mod compose;
pub mod doubt;
pub mod first;
pub mod google;
mod hash;
pub mod guard;
pub mod heights;
pub mod index;
pub mod invite;
pub mod leave;
pub mod line;
pub mod logo;
pub mod message;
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
