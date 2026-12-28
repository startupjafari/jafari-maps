//! The pictures of an installed source once more as WebP: a copy of its file,
//! about four times smaller. The coder is `ffmpeg` of the machine; the server
//! needs none, it only passes the pictures on. For photographs alone: colours
//! that stand for numbers would become other numbers.

use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, OpenFlags, params};
use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

const BATCH: usize = 256;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Smaller {
    pub tiles: u64,
    pub converted: u64,
    pub bytes_before: u64,
    pub bytes: u64,
}

fn webp(picture: &[u8], quality: u8) -> Result<Vec<u8>> {
    let mut p = Command::new("ffmpeg")
        .args([
            "-v",
            "error",
            "-threads",
            "1",
            "-f",
            "image2pipe",
            "-i",
            "pipe:0",
        ])
        .args(["-c:v", "libwebp", "-compression_level", "5", "-quality"])
        .arg(quality.to_string())
        .args(["-frames:v", "1", "-f", "image2pipe", "pipe:1"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .context("ffmpeg cannot be started")?;
    let (mut to, mut from) = (p.stdin.take(), p.stdout.take());
    // A picture is read as a whole before the first byte of the answer.
    let sent = to.take().map(|mut t| t.write_all(picture));
    let mut out = Vec::new();
    if let Some(f) = &mut from {
        f.read_to_end(&mut out)?;
    }
    let good = p.wait()?.success() && sent.is_some_and(|s| s.is_ok());
    let kind = out.starts_with(b"RIFF") && out.get(8..12) == Some(b"WEBP");
    ensure!(
        good && kind,
        "ffmpeg cannot read a picture or has no libwebp"
    );
    Ok(out)
}

type Row = (i64, String, i64, i64, Vec<u8>, [f64; 4], String, Vec<u8>);

/// Copies `old` to `new`, which goes on if it is there. The sums stay those of
/// the pictures as they came, so an update still tells what has changed.
pub fn smaller(
    old: &Path,
    new: &Path,
    quality: u8,
    threads: usize,
    told: &mut dyn FnMut(u64, u64),
) -> Result<Smaller> {
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let from =
        Connection::open_with_flags(old, flags).with_context(|| old.display().to_string())?;
    let mut to = crate::store::items::file(new)?;
    // A copy that breaks off is made again: no need to wait for the disk.
    to.pragma_update(None, "synchronous", "NORMAL")?;
    let last: i64 = from.query_row("SELECT coalesce(max(row), 0) FROM items", [], |r| r.get(0))?;
    let mut at: i64 = to.query_row("SELECT coalesce(max(row), 0) FROM items", [], |r| r.get(0))?;
    loop {
        let rows: Vec<Row> = from
            .prepare_cached(
                "SELECT row, id, since, till, hash, w, s, e, n, names, body FROM items
                 WHERE row > ?1 AND category IS NULL AND until IS NULL ORDER BY row LIMIT ?2",
            )?
            .query_map(params![at, BATCH as i64], |r| {
                let place = [r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?];
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    place,
                    r.get(9)?,
                    r.get(10)?,
                ))
            })?
            .collect::<rusqlite::Result<_>>()?;
        let Some(end) = rows.last().map(|r| r.0) else {
            break;
        };
        let next = AtomicUsize::new(0);
        let work = || {
            let mut made = Vec::new();
            while let Some(r) = rows.get(next.fetch_add(1, Ordering::Relaxed)) {
                if !matches!(r.6.as_str(), "image/png" | "image/jpeg") {
                    continue;
                }
                let new = webp(&r.7, quality).with_context(|| r.1.clone())?;
                if new.len() < r.7.len() {
                    made.push((r.0, new));
                }
            }
            anyhow::Ok(made)
        };
        let made = std::thread::scope(|s| {
            let all: Vec<_> = (0..threads.max(1)).map(|_| s.spawn(work)).collect();
            let mut made = std::collections::HashMap::new();
            for t in all {
                made.extend(t.join().map_err(|_| anyhow::anyhow!("a thread broke"))??);
            }
            anyhow::Ok(made)
        })?;
        let tx = to.transaction()?;
        for (row, id, since, till, hash, [w, s, e, n], media, body) in &rows {
            let (media, body) = match made.get(row) {
                Some(b) => ("image/webp", b),
                None => (media.as_str(), body),
            };
            tx.prepare_cached(
                "INSERT INTO items (row, id, since, till, hash, w, s, e, n, names, body)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            )?
            .execute(params![row, id, since, till, hash, w, s, e, n, media, body])?;
            tx.prepare_cached("INSERT INTO boxes (row, w, e, s, n) VALUES (?1, ?2, ?3, ?4, ?5)")?
                .execute(params![row, w, e, s, n])?;
        }
        tx.commit()?;
        at = end;
        told(at as u64, last as u64);
    }
    // Everything has to be there, whatever breaks there were.
    let count = |c: &Connection| -> Result<(u64, u64, u64)> {
        let sql = "SELECT count(*), coalesce(sum(names = 'image/webp'), 0),
                   coalesce(sum(length(body)), 0) FROM items";
        let n = |r: &rusqlite::Row, i| r.get::<_, i64>(i).map(i64::unsigned_abs);
        Ok(c.query_row(sql, [], |r| Ok((n(r, 0)?, n(r, 1)?, n(r, 2)?)))?)
    };
    let (a, b) = (count(&from)?, count(&to)?);
    ensure!(a.0 == b.0, "{} of {} tiles were copied", b.0, a.0);
    to.pragma_update(None, "wal_checkpoint", "TRUNCATE")?;
    Ok(Smaller {
        tiles: b.0,
        converted: b.1,
        bytes_before: a.2,
        bytes: b.2,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copy_has_the_same_tiles_and_goes_on() {
        let dir = tempfile::tempdir().unwrap();
        let (old, new) = (dir.path().join("a.db"), dir.path().join("b.db"));
        let c = crate::store::items::file(&old).unwrap();
        let n = super::super::encode::SIDE;
        let noise = |i: usize| (i.wrapping_mul(2_654_435_761) >> 13) as u8 % 32;
        let pixel = |i: usize| {
            [
                (i % n) as u8 / 2 + noise(i),
                (i / n) as u8 / 2 + noise(i + 9),
                noise(i * 3),
                255,
            ]
        };
        let picture = super::super::encode::png(&(0..n * n).map(pixel).collect::<Vec<_>>());
        let put = |id: &str, media: &str, body: &[u8]| {
            c.execute(
                "INSERT INTO items (id, since, till, hash, w, s, e, n, names, body)
                 VALUES (?1, 1, ?2, x'01', 0, 0, 1, 1, ?3, ?4)",
                params![id, i64::MAX, media, body],
            )
            .unwrap();
        };
        put("1/0/0", "image/png", &picture);
        put("1/1/0", "text/plain", b"stays");
        if Command::new("ffmpeg").arg("-version").output().is_err() {
            return; // Not a part of the product.
        }
        let done = smaller(&old, &new, 85, 2, &mut |_, _| {}).unwrap();
        assert_eq!((done.tiles, done.converted), (2, 1), "{done:?}");
        assert!(done.bytes < done.bytes_before);
        put("1/0/1", "image/png", &picture);
        let done = smaller(&old, &new, 85, 2, &mut |_, _| {}).unwrap();
        assert_eq!((done.tiles, done.converted), (3, 2));
        put("1/1/1", "image/png", b"not a picture");
        assert!(smaller(&old, &new, 85, 2, &mut |_, _| {}).is_err());
    }
}
