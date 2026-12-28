//! Which layers of sources and themes somebody may see.
//!
//! Sources belong to the first organization, like all common data. Without a
//! setting everybody who sees the map sees a built-in source. Everything else,
//! be it a file, a source of the administrator or one from a package, and
//! whatever is internal takes signing in: nothing of one's own becomes public
//! by itself. A restriction names a role and people of the first
//! organization, so members of other organizations never pass it. What may
//! not be seen looks as if it did not exist.

use crate::App;
use crate::auth::Principal;
use crate::store::{LayerAccess, Reader, SourceAccess, StoreError, Theme};
use dataengine::SourceState;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Layers one person sees.
pub struct Shown {
    /// In every state, also disabled and unavailable ones.
    pub sources: Vec<Arc<SourceState>>,
    /// Those over a source are here only together with it.
    pub themes: Vec<Arc<Theme>>,
}

/// Everything, before it is known who asks.
pub struct State {
    first_org: Option<String>,
    pub sources: Vec<Arc<SourceState>>,
    pub access: SourceAccess,
    pub themes: Vec<Arc<Theme>>,
}

/// Open pages ask every few seconds, and a map with every movement.
const KEEP: Duration = Duration::from_secs(1);

#[derive(Default)]
pub struct Cache(Mutex<(u64, Option<Kept>)>);

type Kept = (Instant, Arc<State>);

/// The access in force.
pub fn effective(s: &SourceState, set: &SourceAccess) -> Option<LayerAccess> {
    match set.get(&s.definition.id) {
        Some(a) => a.clone(),
        None => (!s.builtin || s.definition.internal).then(LayerAccess::default),
    }
}

impl State {
    pub fn first_org(&self) -> Option<&str> {
        self.first_org.as_deref()
    }

    fn allows(&self, access: Option<&LayerAccess>, p: &Principal) -> bool {
        access.is_none() || p.org().is_ok_and(|org| self.lets(access, org, &p.reader()))
    }

    fn lets(&self, access: Option<&LayerAccess>, org: &str, who: &Reader) -> bool {
        let Some(a) = access else { return true };
        // The role of an owner opens every layer, but only at home.
        Some(org) == self.first_org.as_deref() && a.allows(who)
    }

    /// What somebody would see who is not here now.
    pub fn sources_for(&self, org: &str, who: &Reader) -> Vec<Arc<SourceState>> {
        let all = self.sources.iter();
        all.filter(|s| self.lets(effective(s, &self.access).as_ref(), org, who))
            .cloned()
            .collect()
    }

    fn source(&self, id: &str, p: &Principal) -> Option<&Arc<SourceState>> {
        self.sources
            .iter()
            .find(|s| s.definition.id == id)
            .filter(|s| self.allows(effective(s, &self.access).as_ref(), p))
    }
}

impl App {
    /// Blocking. The state of a moment ago, but never older than the last
    /// change made here.
    pub fn layer_state(&self) -> Result<Arc<State>, StoreError> {
        let changes = {
            let c = self.shown.0.lock().unwrap_or_else(|e| e.into_inner());
            if let Some((t, s)) = &c.1
                && t.elapsed() < KEEP
            {
                return Ok(s.clone());
            }
            c.0
        };
        let sources = match &self.engine {
            Some(e) => e.sources().map_err(anyhow::Error::from)?,
            None => Vec::new(),
        };
        let s = Arc::new(State {
            first_org: self.store.first_org()?,
            sources: sources.into_iter().map(Arc::new).collect(),
            access: self.store.source_access()?,
            themes: self.store.themes()?.into_iter().map(Arc::new).collect(),
        });
        let mut c = self.shown.0.lock().unwrap_or_else(|e| e.into_inner());
        if c.0 == changes {
            c.1 = Some((Instant::now(), s.clone()));
        }
        Ok(s)
    }

    /// After every change of a source, its access or a theme.
    pub fn layers_changed(&self) {
        let mut c = self.shown.0.lock().unwrap_or_else(|e| e.into_inner());
        c.0 += 1;
        c.1 = None;
    }

    /// Blocking.
    pub fn shown(&self, p: &Principal) -> Result<Shown, StoreError> {
        let s = self.layer_state()?;
        Ok(Shown {
            sources: s
                .sources
                .iter()
                .filter(|x| s.allows(effective(x, &s.access).as_ref(), p))
                .cloned()
                .collect(),
            themes: s
                .themes
                .iter()
                .filter(|t| {
                    s.allows(t.access.as_ref(), p)
                        && t.source.as_ref().is_none_or(|id| s.source(id, p).is_some())
                })
                .cloned()
                .collect(),
        })
    }

    /// Blocking. [`StoreError::NotFound`] also when it may not be seen.
    pub fn shown_source(&self, id: &str, p: &Principal) -> Result<Arc<SourceState>, StoreError> {
        let s = self.layer_state()?;
        s.source(id, p).cloned().ok_or(StoreError::NotFound)
    }
}
