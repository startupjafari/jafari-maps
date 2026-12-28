//! Frames of cameras the owner has allowed: fetched for whoever looks, never
//! stored, and not more often than every ten seconds.

use crate::engine::Core;
use crate::formats::wms;
use crate::net::Get;
use crate::store::lock;
use crate::{Error, Result};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const FRESH: Duration = Duration::from_secs(10);
const MAX_FRAME: u64 = 5_000_000;
/// All frames together.
const MAX_MEMORY: usize = 64_000_000;
const MAX_FRAMES: usize = 1000;

type Picture = (Vec<u8>, &'static str);

/// `None` in the frame: the camera did not answer, do not ask at once again.
#[derive(Default)]
struct Slot {
    frame: Option<(Instant, Option<Picture>)>,
}

impl Slot {
    fn fresh(&self) -> bool {
        self.frame.as_ref().is_some_and(|f| f.0.elapsed() < FRESH)
    }
}

type Shared = Arc<Mutex<Slot>>;

/// By source and object.
#[derive(Default)]
pub struct Frames(Mutex<HashMap<(String, String), Shared>>);

impl Frames {
    fn slot(&self, id: &str, object: &str) -> Result<Shared> {
        let mut all = lock(&self.0);
        let key = (id.to_owned(), object.to_owned());
        if let Some(s) = all.get(&key) {
            return Ok(s.clone());
        }
        let mut bytes = 0;
        // A locked slot is being filled: it stays.
        all.retain(|_, s| match s.try_lock() {
            Ok(s) => {
                bytes += s
                    .frame
                    .as_ref()
                    .and_then(|f| f.1.as_ref())
                    .map_or(0, |p| p.0.len());
                s.fresh()
            }
            Err(_) => {
                bytes += MAX_FRAME as usize;
                true
            }
        });
        if bytes > MAX_MEMORY || all.len() >= MAX_FRAMES {
            return Err(Error::Busy);
        }
        let s = Arc::new(Mutex::new(Slot::default()));
        all.insert(key, s.clone());
        Ok(s)
    }
}

impl Core {
    pub fn snapshot(&self, id: &str, object: &str) -> Result<Picture> {
        let e = self.entry(id)?;
        if e.definition.theme != "cameras" {
            return Err(Error::NotFound);
        }
        if !self.enabled(&e) {
            return Err(Error::Blocked("disabled"));
        }
        if let Some(why) = self.blocked(&e) {
            return Err(Error::Blocked(why));
        }
        let o = self.object(id, object)?;
        let url = o
            .props
            .get("snapshot")
            .and_then(|v| v.as_str())
            .ok_or(Error::NotFound)?;
        let slot = self.frames.slot(id, object)?;
        // Everybody who wants the same frame waits here for one request.
        let mut slot = lock(&slot);
        if !slot.fresh() {
            let frame = self.frame(url, e.definition.internal);
            let failed = frame.as_ref().err().map(|e| e.to_string());
            slot.frame = Some((Instant::now(), frame.as_ref().ok().cloned()));
            if let Some(e) = failed {
                tracing::debug!(source = id, "no frame: {e}");
            }
            return frame;
        }
        let frame = slot.frame.as_ref().and_then(|f| f.1.clone());
        frame.ok_or(Error::Net(crate::net::NetError::Connect))
    }

    fn frame(&self, url: &str, internal: bool) -> Result<Picture> {
        // Without the key of the source: the address comes from its data.
        let r = self.fetch.get(&Get {
            url: url.into(),
            internal,
            max_bytes: MAX_FRAME,
            timeout: Some(Duration::from_secs(10)),
            ..Get::default()
        })?;
        let (media, _) = wms::picture(&r.bytes)
            .map_err(|_| Error::Invalid("the camera did not send a picture".into()))?;
        Ok((r.bytes, media))
    }
}
