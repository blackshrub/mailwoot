//! The mail engine: `store` keeps every mail on disk, `index` answers what a list shows, `words` and `query` answer a search,
//! and `people` suggests whom to write to.
pub mod bits;
mod hash;
pub mod first;
pub mod heights;
pub mod index;
pub mod line;
pub mod names;
pub mod people;
pub mod place;
pub mod query;
pub mod store;
pub mod text;
pub mod when;
pub mod words;
