//! The mail engine: `store` keeps every mail on disk, `index` answers what a list shows, `words` and `query` answer a search,
//! and `people` suggests whom to write to. `sync` keeps all of it the same as Gmail, with `changes` for what the person did and `outbox`
//! for what they sent. `worker` runs that for all accounts at once, and `google` signs in.
pub mod bits;
pub mod changes;
pub mod compose;
pub mod first;
pub mod google;
mod hash;
pub mod heights;
pub mod index;
pub mod line;
pub mod message;
pub mod names;
pub mod outbox;
pub mod page;
pub mod people;
pub mod place;
pub mod query;
pub mod store;
pub mod sync;
pub mod text;
pub mod when;
pub mod words;
pub mod worker;
