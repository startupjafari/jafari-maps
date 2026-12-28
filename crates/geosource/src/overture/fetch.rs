//! Taking a country out of a release without downloading the release.
//!
//! The catalogue (STAC) gives the box of every file, the footer of a Parquet
//! file the box of every group of rows. Only the columns we read of the
//! groups that touch the area are requested, with HTTP ranges, and written to
//! a new Parquet file as they are, without decoding.

use super::Kind;
use crate::fetch::{Client, FREE_LIMIT, FetchError, Progress, check_space, in_parallel};
use crate::registry;
use bytes::Bytes;
use parquet::column::writer::ColumnCloseResult;
use parquet::file::metadata::{ParquetMetaData, ParquetMetaDataReader};
use parquet::file::properties::{ReaderProperties, WriterProperties};
use parquet::file::reader::RowGroupReader;
use parquet::file::serialized_reader::SerializedRowGroupReader;
use parquet::file::writer::SerializedFileWriter;
use parquet::record::Row;
use parquet::schema::types::Type;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

const CATALOG: &str = "https://stac.overturemaps.org";
/// Footers of real files are 0.7 to 3.3 MB.
const MAX_FOOTER: u64 = 64 << 20;
/// Columns closer than this are fetched in one request.
const GAP: u64 = 64 << 10;

type Result<T> = std::result::Result<T, FetchError>;

/// Groups of rows of one remote file.
struct Part {
    name: String,
    url: String,
    etag: String,
    meta: ParquetMetaData,
    /// Leaf columns to keep.
    columns: Vec<usize>,
    /// Group and the bytes to request for it.
    groups: Vec<(usize, Vec<Range<u64>>)>,
}

pub struct Slice {
    pub kind: Kind,
    pub release: String,
    /// Rows in the chosen groups; some of them lie outside of the area.
    pub rows: i64,
    /// Bytes to download; the footers are here already.
    pub bytes: u64,
    parts: Vec<Part>,
}

fn bad(url: &str, reason: impl ToString) -> FetchError {
    FetchError::Http {
        url: url.into(),
        reason: reason.to_string(),
    }
}

/// West, south, east, north in degrees.
type Box4 = [f64; 4];

fn box4(v: &Value) -> Option<Box4> {
    let a = v.as_array().filter(|a| a.len() == 4)?;
    let mut out = [0.0; 4];
    for (o, v) in out.iter_mut().zip(a) {
        *o = v.as_f64()?;
    }
    Some(out)
}

fn touches(b: &Box4, area: &[Box4]) -> bool {
    area.iter()
        .any(|a| b[0] <= a[2] && a[0] <= b[2] && b[1] <= a[3] && a[1] <= b[3])
}

/// The newest release in the catalogue.
pub fn latest(client: &Client) -> Result<String> {
    let url = format!("{CATALOG}/catalog.json");
    let v = json(client, &url)?;
    let r = v["latest"]
        .as_str()
        .ok_or_else(|| bad(&url, "no release"))?;
    check_release(r)?;
    Ok(r.to_owned())
}

/// It becomes a directory name.
fn check_release(r: &str) -> Result<()> {
    let ok = |b: u8| b.is_ascii_digit() || b == b'-' || b == b'.';
    if r.is_empty() || r.starts_with('.') || !r.bytes().all(ok) {
        return Err(FetchError::Unknown("a proper release name"));
    }
    Ok(())
}

fn json(client: &Client, url: &str) -> Result<Value> {
    let text = client.text(url, 8 << 20)?;
    serde_json::from_str(&text).map_err(|e| bad(url, e))
}

/// Finds what to download for the area, a list of boxes.
pub fn plan(client: &Client, release: &str, kind: Kind, area: &[Box4]) -> Result<Slice> {
    plan_at(client, CATALOG, release, kind, area)
}

fn plan_at(
    client: &Client,
    catalog: &str,
    release: &str,
    kind: Kind,
    area: &[Box4],
) -> Result<Slice> {
    check_release(release)?;
    let base = format!("{catalog}/{release}/{}/{}", kind.theme(), kind.name());
    let url = format!("{base}/collection.json");
    let collection = json(client, &url)?;
    let empty = Vec::new();
    let items: Vec<&str> = collection["links"]
        .as_array()
        .unwrap_or(&empty)
        .iter()
        .filter(|l| l["rel"] == "item")
        .filter_map(|l| l["href"].as_str())
        .collect();
    let boxes = collection["extent"]["spatial"]["bbox"]
        .as_array()
        .unwrap_or(&empty);
    if items.is_empty() {
        return Err(bad(&url, "no files in the catalogue"));
    }
    // The first box is of the whole, then one for each file. Should that
    // change, every item is asked.
    let known = boxes.len() == items.len() + 1;
    let wanted: Vec<&str> = items
        .iter()
        .enumerate()
        .filter(|(i, _)| !known || box4(&boxes[i + 1]).is_none_or(|b| touches(&b, area)))
        .map(|(_, u)| *u)
        .collect();
    let parts = in_parallel(4, &wanted, |url| part(client, url, kind, area))?;
    let parts: Vec<Part> = parts.into_iter().flatten().collect();
    let groups = || {
        parts
            .iter()
            .flat_map(|p| p.groups.iter().map(move |g| (p, g)))
    };
    Ok(Slice {
        kind,
        release: release.into(),
        rows: groups()
            .map(|(p, g)| p.meta.row_group(g.0).num_rows())
            .sum(),
        bytes: groups()
            .flat_map(|(_, g)| &g.1)
            .map(|r| r.end - r.start)
            .sum(),
        parts,
    })
}

/// A remote file and what its end says about it.
struct Footer {
    url: String,
    etag: String,
    size: u64,
    meta: ParquetMetaData,
    /// Bytes of the end itself.
    footer: u64,
}

fn footer(client: &Client, v: &Value, item: &str) -> Result<Footer> {
    let url = v["assets"]["aws"]["href"]
        .as_str()
        .ok_or_else(|| bad(item, "no address of the file"))?;
    let head = client.head(url)?;
    let size = head.size()?;
    let etag = head
        .etag
        .ok_or(FetchError::Unknown("the tag of the file"))?;
    let broken = || bad(url, "not a Parquet file");
    let tail = client.range(url, &etag, size.saturating_sub(8)..size)?;
    let (length, magic) = tail.split_first_chunk::<4>().ok_or_else(broken)?;
    let length = u64::from(u32::from_le_bytes(*length));
    if magic != b"PAR1" || length > MAX_FOOTER || length + 12 > size {
        return Err(broken());
    }
    let footer = client.range(url, &etag, size - 8 - length..size - 8)?;
    let meta = ParquetMetaDataReader::decode_metadata(&footer).map_err(|e| bad(url, e))?;
    Ok(Footer {
        url: url.into(),
        etag,
        size,
        meta,
        footer: length,
    })
}

fn part(client: &Client, item: &str, kind: Kind, area: &[Box4]) -> Result<Option<Part>> {
    let v = json(client, item)?;
    if box4(&v["bbox"]).is_some_and(|b| !touches(&b, area)) {
        return Ok(None);
    }
    let Footer {
        url,
        etag,
        size,
        meta,
        ..
    } = footer(client, &v, item)?;
    let (url, broken) = (url.as_str(), || bad(&url, "not a Parquet file"));
    let schema = meta.file_metadata().schema_descr();
    let leaf = |i: usize| schema.column(i).path().parts()[0].clone();
    let columns: Vec<usize> = (0..schema.num_columns())
        .filter(|&i| kind.columns().contains(&leaf(i).as_str()))
        .collect();
    if Kind::of(meta.file_metadata().schema()) != Some(kind) {
        return Err(bad(url, "unexpected columns"));
    }
    let mut groups = Vec::new();
    for (i, g) in meta.row_groups().iter().enumerate() {
        if group_box(g).is_some_and(|b| !touches(&b, area)) {
            continue;
        }
        let mut ranges: Vec<Range<u64>> = Vec::new();
        for &c in &columns {
            let (at, len) = g.column(c).byte_range();
            if at.checked_add(len).is_none_or(|e| e > size) || len == 0 {
                return Err(broken());
            }
            match ranges.last_mut() {
                Some(r) if at >= r.end && at - r.end <= GAP => r.end = at + len,
                _ => ranges.push(at..at + len),
            }
        }
        groups.push((i, ranges));
    }
    if groups.is_empty() {
        return Ok(None);
    }
    let number = v["id"].as_str().unwrap_or("");
    if number.is_empty() || !number.bytes().all(|b| b.is_ascii_digit()) {
        return Err(bad(item, "no number of the file"));
    }
    Ok(Some(Part {
        name: format!("{}-{number}.parquet", kind.name()),
        url: url.to_owned(),
        etag,
        columns,
        groups,
        meta,
    }))
}

/// Reads a few columns of a whole type of the release, `divisions/division`
/// for example, without keeping a file. Returns the bytes transferred; more
/// than `limit` are refused before the first column is requested.
pub fn scan(
    client: &Client,
    release: &str,
    kind: (&str, &str),
    columns: &[&str],
    limit: u64,
    each: &mut dyn FnMut(&Row),
) -> Result<u64> {
    check_release(release)?;
    let base = format!("{CATALOG}/{release}/{}/{}", kind.0, kind.1);
    let collection = json(client, &format!("{base}/collection.json"))?;
    let links = collection["links"].as_array().cloned().unwrap_or_default();
    let items = links.iter().filter(|l| l["rel"] == "item");
    let items: Vec<&str> = items.filter_map(|l| l["href"].as_str()).collect();
    let files = in_parallel(4, &items, |item| footer(client, &json(client, item)?, item))?;
    let mut bytes: u64 = files.iter().map(|f| f.footer).sum();
    let wanted = |name: &str| columns.contains(&name);
    let mut ranges = Vec::new();
    for f in &files {
        for (i, g) in f.meta.row_groups().iter().enumerate() {
            let own = g.columns().iter();
            let own = own.filter(|c| wanted(c.column_path().parts()[0].as_str()));
            let own: Vec<Range<u64>> = own
                .map(|c| c.byte_range())
                .map(|(at, len)| at..at.saturating_add(len))
                .collect();
            bytes += own.iter().map(|r| r.end - r.start).sum::<u64>();
            ranges.push((f, i, own));
        }
    }
    if bytes > limit {
        return Err(FetchError::NeedsConfirmation { bytes });
    }
    for (f, i, own) in ranges {
        let broken = |e: parquet::errors::ParquetError| bad(&f.url, e);
        let pieces = in_parallel(4, &own, |r| {
            let body = client.range(&f.url, &f.etag, r.clone())?;
            Ok((r.start, Bytes::from(body)))
        })?;
        let schema = f.meta.file_metadata().schema();
        let fields = schema.get_fields().iter().filter(|c| wanted(c.name()));
        let projection = Type::group_type_builder(schema.name())
            .with_fields(fields.cloned().collect())
            .build()
            .map_err(broken)?;
        let group = SerializedRowGroupReader::new(
            Arc::new(Pieces(pieces)),
            f.meta.row_group(i),
            f.meta.page_index_for_row_group(i),
            Arc::new(ReaderProperties::builder().build()),
        )
        .map_err(broken)?;
        for row in group.get_row_iter(Some(projection)).map_err(broken)? {
            each(&row.map_err(broken)?);
        }
    }
    Ok(bytes)
}

/// `None` when the file has no usable statistics: then the group is taken.
fn group_box(g: &parquet::file::metadata::RowGroupMetaData) -> Option<Box4> {
    let edge = |name: &str, max: bool| {
        let c = g
            .columns()
            .iter()
            .find(|c| c.column_path().string() == name)?;
        let s = c.statistics()?;
        let b = if max {
            s.max_bytes_opt()?
        } else {
            s.min_bytes_opt()?
        };
        // Releases have used both widths.
        match b.len() {
            4 => Some(f64::from(f32::from_le_bytes(b.try_into().ok()?))),
            8 => Some(f64::from_le_bytes(b.try_into().ok()?)),
            _ => None,
        }
    };
    Some([
        edge("bbox.xmin", false)?,
        edge("bbox.ymin", false)?,
        edge("bbox.xmax", true)?,
        edge("bbox.ymax", true)?,
    ])
}

/// Downloads the slice to `<data>/sources/overture/<region>/<release>/` and
/// adds it to the record there. Finished groups of rows survive a broken run.
pub fn download(
    client: &Client,
    slice: &Slice,
    region: &str,
    data: &Path,
    confirmed: Option<u64>,
    progress: Progress,
) -> Result<PathBuf> {
    if slice.bytes > FREE_LIMIT && confirmed.is_none_or(|c| c < slice.bytes) {
        return Err(FetchError::NeedsConfirmation { bytes: slice.bytes });
    }
    let source = &registry::OVERTURE;
    let dir = crate::fetch::source_dir(data, source, region, &slice.release);
    std::fs::create_dir_all(&dir)?;
    // The pieces and the file made of them.
    check_space(&dir, slice.bytes.saturating_mul(2))?;
    let done = AtomicU64::new(0);
    let mut records = Vec::new();
    for p in &slice.parts {
        let groups: Vec<usize> = p.groups.iter().map(|g| g.0).collect();
        if let Some(have) = crate::fetch::recorded(&dir, &p.name)
            && have["etag"] == p.etag.as_str()
            && have["row_groups"] == serde_json::json!(groups)
        {
            records.push(have);
            let bytes: u64 = p
                .groups
                .iter()
                .flat_map(|g| &g.1)
                .map(|r| r.end - r.start)
                .sum();
            progress(
                done.fetch_add(bytes, Ordering::Relaxed) + bytes,
                slice.bytes,
            );
            continue;
        }
        let pieces = dir.join(format!(".{}.part", p.name));
        std::fs::create_dir_all(&pieces)?;
        let file = |r: &Range<u64>| {
            // The tag keeps pieces of another state of the file apart.
            let tag: String = p.etag.chars().filter(char::is_ascii_alphanumeric).collect();
            pieces.join(format!("{tag}-{}-{}", r.start, r.end))
        };
        let ranges: Vec<Range<u64>> = p.groups.iter().flat_map(|g| g.1.clone()).collect();
        in_parallel(4, &ranges, |r| {
            let (path, len) = (file(r), r.end - r.start);
            if path.metadata().map_or(0, |m| m.len()) != len {
                let body = client.range(&p.url, &p.etag, r.clone())?;
                let tmp = path.with_extension("new");
                std::fs::write(&tmp, &body)?;
                std::fs::rename(tmp, &path)?;
            }
            progress(done.fetch_add(len, Ordering::Relaxed) + len, slice.bytes);
            Ok(())
        })?;
        let tmp = pieces.join("file");
        assemble(p, slice.kind, &tmp, &file)?;
        let body = std::fs::File::open(&tmp)?;
        body.sync_all()?;
        let mut hash = Sha256::new();
        let mut reader = std::io::BufReader::with_capacity(1 << 20, body);
        let bytes = std::io::copy(&mut reader, &mut HashWriter(&mut hash))?;
        let sum: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
        std::fs::rename(&tmp, dir.join(&p.name))?;
        std::fs::remove_dir_all(&pieces)?;
        records.push(serde_json::json!({
            "name": p.name, "url": p.url, "bytes": bytes, "checksum": {"sha256": sum},
            "etag": p.etag, "row_groups": groups,
        }));
    }
    crate::fetch::write_files(
        source,
        region,
        &slice.release,
        source.license,
        records,
        &dir,
    )?;
    Ok(dir)
}

struct HashWriter<'a>(&'a mut Sha256);

impl std::io::Write for HashWriter<'_> {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        self.0.update(b);
        Ok(b.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Offset of the piece in the remote file and its bytes.
struct Pieces(Vec<(u64, Bytes)>);

impl parquet::file::reader::Length for Pieces {
    fn len(&self) -> u64 {
        self.0.last().map_or(0, |(at, b)| at + b.len() as u64)
    }
}

impl parquet::file::reader::ChunkReader for Pieces {
    type T = std::io::Cursor<Bytes>;

    fn get_read(&self, start: u64) -> parquet::errors::Result<Self::T> {
        self.0
            .iter()
            .find(|(at, b)| (*at..at + b.len() as u64).contains(&start))
            .map(|(at, b)| std::io::Cursor::new(b.slice((start - at) as usize..)))
            .ok_or_else(|| parquet::errors::ParquetError::EOF("piece not downloaded".into()))
    }

    fn get_bytes(&self, start: u64, length: usize) -> parquet::errors::Result<Bytes> {
        let c = self.get_read(start)?.into_inner();
        if c.len() < length {
            return Err(parquet::errors::ParquetError::EOF("piece too short".into()));
        }
        Ok(c.slice(..length))
    }
}

fn assemble(p: &Part, kind: Kind, out: &Path, file: &dyn Fn(&Range<u64>) -> PathBuf) -> Result<()> {
    let broken = |e: parquet::errors::ParquetError| bad(&p.url, e);
    let whole = p.meta.file_metadata();
    let schema = super::projection(whole.schema(), kind).map_err(|e| bad(&p.url, e))?;
    let mut w = SerializedFileWriter::new(
        std::fs::File::create(out)?,
        Arc::new(schema),
        Arc::new(WriterProperties::new()),
    )
    .map_err(broken)?;
    for (g, ranges) in &p.groups {
        let mut pieces = Vec::with_capacity(ranges.len());
        for r in ranges {
            pieces.push((r.start, Bytes::from(std::fs::read(file(r))?)));
        }
        let pieces = Pieces(pieces);
        let group = p.meta.row_group(*g);
        let mut to = w.next_row_group().map_err(broken)?;
        for &c in &p.columns {
            let metadata = group.column(c).clone();
            let close = ColumnCloseResult {
                bytes_written: metadata.compressed_size() as u64,
                rows_written: group.num_rows() as u64,
                metadata,
                bloom_filter: None,
                column_index: None,
                offset_index: None,
            };
            to.append_column(&pieces, close).map_err(broken)?;
        }
        to.close().map_err(broken)?;
    }
    w.close().map_err(broken)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::sync::Mutex;

    /// Serves `files` by path, with ranges and tags; returns the address and
    /// the log of `path from-to`.
    fn serve(files: Vec<(String, Vec<u8>)>) -> (String, Arc<Mutex<Vec<String>>>) {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", l.local_addr().unwrap());
        let log = Arc::new(Mutex::new(Vec::new()));
        let (seen, own) = (log.clone(), base.clone());
        std::thread::spawn(move || {
            for s in l.incoming() {
                let mut s = s.unwrap();
                let mut lines = BufReader::new(s.try_clone().unwrap()).lines();
                let first = lines.next().and_then(|l| l.ok()).unwrap_or_default();
                let mut range = None;
                for l in lines.map_while(|l| l.ok()).take_while(|l| !l.is_empty()) {
                    if let Some(v) = l.to_ascii_lowercase().strip_prefix("range: bytes=") {
                        let (a, b) = v.split_once('-').unwrap();
                        range = Some(a.parse::<usize>().unwrap()..b.parse::<usize>().unwrap() + 1);
                    }
                }
                let path = first.split(' ').nth(1).unwrap_or_default();
                seen.lock().unwrap().push(format!("{path} {range:?}"));
                let Some((_, body)) = files.iter().find(|f| f.0 == path) else {
                    let _ = s.write_all(b"HTTP/1.1 404 No\r\nContent-Length: 0\r\n\r\n");
                    continue;
                };
                let mut body = body.clone();
                if path.ends_with(".json") {
                    let text = String::from_utf8(body).unwrap();
                    body = text.replace("BASE", &own).into_bytes();
                }
                let all = body.len();
                let head = match range {
                    Some(r) => {
                        body = body[r.clone()].to_vec();
                        let (a, b) = (r.start, r.end - 1);
                        format!("HTTP/1.1 206 Part\r\nContent-Range: bytes {a}-{b}/{all}\r\n")
                    }
                    None => "HTTP/1.1 200 OK\r\n".into(),
                };
                let n = body.len();
                let _ = s.write_all(
                    format!(
                        "{head}ETag: \"t-1\"\r\nContent-Length: {n}\r\nConnection: close\r\n\r\n"
                    )
                    .as_bytes(),
                );
                if !first.starts_with("HEAD") {
                    let _ = s.write_all(&body);
                }
            }
        });
        (base, log)
    }

    #[test]
    fn takes_only_the_rows_near_the_area() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("whole.parquet");
        super::super::tests::places(
            &path,
            &[
                ("almaty", "Аптека", 76.9, 43.2),
                ("moscow", "Аптека", 37.6, 55.7),
                ("astana", "Кафе", 71.4, 51.1),
            ],
        );
        let whole = std::fs::read(&path).unwrap();
        let json = |v: Value| v.to_string().into_bytes();
        let item = |n: &str, bbox: Value| {
            let href = format!("BASE/{n}.parquet");
            json(serde_json::json!({"id": n, "bbox": bbox, "assets": {"aws": {"href": href}}}))
        };
        let (near, far) = ([30, 40, 80, 60], [-10, 0, 0, 10]);
        let link = |n: &str| serde_json::json!({"rel": "item", "href": format!("BASE/{n}.json")});
        let collection = json(serde_json::json!({
            "links": [{"rel": "root", "href": "x"}, link("00000"), link("00001")],
            "extent": {"spatial": {"bbox": [[-180, -90, 180, 90], far, near]}},
        }));
        let root = "/2026-12-16.0/places/place/collection.json".to_owned();
        let (base, log) = serve(vec![
            (root, collection),
            (
                "/00000.json".into(),
                item("00000", far.into_iter().collect()),
            ),
            (
                "/00001.json".into(),
                item("00001", near.into_iter().collect()),
            ),
            ("/00001.parquet".into(), whole),
        ]);
        let client = Client::for_tests();
        let area = [[70.0, 50.0, 72.0, 52.0], [76.0, 43.0, 77.0, 44.0]];
        let s = plan_at(&client, &base, "2026-12-16.0", Kind::Place, &area).unwrap();
        assert_eq!((s.rows, s.parts.len()), (2, 1));
        assert!(!log.lock().unwrap().iter().any(|l| l.contains("00000")));
        let out = download(&client, &s, "land", dir.path(), None, &|_, _| {}).unwrap();
        assert!(out.ends_with("sources/overture/land/2026-12-16.0"));
        let found = Mutex::new(Vec::new());
        super::super::read(&out.join("place-00001.parquet"), &|items| {
            let mut f = found.lock().unwrap();
            f.extend(items.into_iter().map(|i| (i.id, i.name.unwrap())));
        })
        .unwrap();
        let mut found = found.into_inner().unwrap();
        found.sort();
        let want = [("almaty", "Аптека"), ("astana", "Кафе")];
        assert_eq!(found, want.map(|(a, b)| (a.to_owned(), b.to_owned())));
        // The second time nothing is transferred.
        let n = log.lock().unwrap().len();
        download(&client, &s, "land", dir.path(), None, &|_, _| {}).unwrap();
        assert_eq!(log.lock().unwrap().len(), n);
        // Complete, with nothing left behind.
        let have = crate::fetch::downloaded(dir.path(), &registry::OVERTURE, "land");
        assert_eq!(have, Some(("2026-12-16.0".into(), out.clone())));
        assert_eq!(std::fs::read_dir(&out).unwrap().count(), 2);
        // An area without data gives nothing to download.
        let s = plan_at(&client, &base, "2026-12-16.0", Kind::Place, &[[-50.0; 4]]).unwrap();
        assert_eq!((s.rows, s.bytes), (0, 0));
        assert!(plan_at(&client, &base, "../x", Kind::Place, &area).is_err());
    }
}
