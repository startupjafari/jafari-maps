//! Jafari GeoSearch: places, addresses and organisations, forward and
//! reverse. See `docs/SEARCH.md`.

mod address;
mod api;
mod area;
mod build;
mod dict;
mod federated;
mod format;
mod index;
mod lexicon;
mod pages;
mod promise;
mod query;
mod reverse;
mod table;
mod text;

pub use address::Located;
pub use api::{Hit, SearchQuery, SearchResponse, Written, parse_coordinates};
pub use area::Border;
pub use build::{Stats, build};
pub use federated::Federated;
pub use index::SearchIndex;
pub use promise::Promise;
pub use query::{MAX_HITS, is_category};
pub use text::normalize;
