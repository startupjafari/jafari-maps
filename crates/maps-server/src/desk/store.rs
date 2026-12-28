//! What is kept of the desk. The texts are encrypted.

use crate::store::{AuditEvent, Result};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Said {
    pub name: String,
    pub requests: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct Command {
    pub id: String,
    pub said: Said,
    /// Of who wrote it; `None`: the user is gone.
    pub author: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Note {
    pub seq: i64,
    pub time: i64,
    pub kind: String,
    /// `None`: nobody has rated it, it was not understood.
    pub good: Option<bool>,
    pub text: Option<String>,
}

/// Sums of a kind of answers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Count {
    pub kind: String,
    pub good: i64,
    pub bad: i64,
    pub unread: i64,
}

pub trait DeskStore {
    fn commands(&self, org: &str) -> Result<Vec<Command>>;
    /// `Forbidden`: the name is taken; `Quota`: there are too many.
    fn command_create(
        &self,
        org: &str,
        id: &str,
        user: &str,
        said: &Said,
        quota: usize,
        e: AuditEvent,
    ) -> Result<()>;
    fn command_replace(&self, org: &str, id: &str, said: &Said, e: AuditEvent) -> Result<()>;
    fn command_delete(&self, org: &str, id: &str, e: AuditEvent) -> Result<()>;

    fn desk_journal_add(
        &self,
        org: &str,
        time: i64,
        kind: &str,
        good: Option<bool>,
        text: Option<&str>,
    ) -> Result<()>;
    /// Newest first, only those with a text.
    fn desk_journal(&self, org: &str, before: Option<i64>, limit: u32) -> Result<Vec<Note>>;
    fn desk_journal_counts(&self, org: &str) -> Result<Vec<Count>>;
    /// The sums stay, the texts go.
    fn desk_journal_clear(&self, org: &str, e: AuditEvent) -> Result<()>;
    fn desk_journal_forget(&self, before: i64) -> Result<()>;
}
