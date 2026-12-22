//! The mail engine: `store` keeps every mail on disk, `index` answers what a list shows, `words` and `query` answer a search.
pub mod bits;
pub mod index;
pub mod query;
pub mod store;
pub mod words;
