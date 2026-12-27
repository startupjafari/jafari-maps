//! Answers to questions about places, people and things. Facts come from
//! Wikidata, sentences are quoted from Wikipedia: nothing is made up. What was
//! not found is said to be not found.

mod ask;
mod build;
mod rel;
mod sense;
pub mod text;
mod zim;

pub use ask::{Answer, Know, Source, Subject, Value};
pub use build::build;
