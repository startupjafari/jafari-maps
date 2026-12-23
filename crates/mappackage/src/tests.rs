use crate::chunk::tests::noise;
use crate::format::{self, Base, Description, Package, Place, Table, encode_head};
use crate::*;
use geobuild::manifest::{self, Manifest, SourceRecord};
use geosource::registry;
use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::{FileExt, MetadataExt};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

struct World {
    dir: tempfile::TempDir,
    key: SigningKey,
    trust: TrustStore,
}

impl World {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let key = SigningKey::generate(&dir.path().join("k")).unwrap();
        let mut trust = TrustStore::open(&dir.path().join("trust")).unwrap();
        trust.add("office", key.public()).unwrap();
        Self { dir, key, trust }
    }

    /// Two "servers": packages are made in `a` and installed in `b`.
    fn set(&self, side: &str, version: &str) -> PathBuf {
        self.dir
            .path()
            .join(side)
            .join("datasets/kazakhstan")
            .join(version)
    }

    fn dataset(&self, version: &str, files: &[(&str, &[u8])]) -> PathBuf {
        let dir = self.set("a", version);
        fs::create_dir_all(&dir).unwrap();
        for (n, b) in files {
            fs::write(dir.join(n), b).unwrap();
        }
        let mut m = empty(version);
        let names: Vec<&str> = files.iter().map(|f| f.0).collect();
        manifest::add_files(&mut m, &dir, &names).unwrap();
        manifest::write(&dir, &m).unwrap();
        dir
    }

    fn pack(&self, version: &str, base: Option<&str>) -> PathBuf {
        let out = self.dir.path().join(format!("{version}.jmp"));
        let o = PackOptions {
            files: None,
            base: base.map(|b| self.set("a", b)),
        };
        create(&self.set("a", version), &out, &self.key, &o, &()).unwrap();
        out
    }

    fn b(&self) -> PathBuf {
        self.dir.path().join("b")
    }

    fn install(&self, p: &Path) -> Result<Installed> {
        install(p, &self.b(), &self.trust, &())
    }

    /// Nothing at all may appear on the disk for a package that is refused.
    fn refused(&self, p: &Path) -> Error {
        let e = self.install(p).unwrap_err();
        assert!(!self.b().exists(), "{e}: something was written");
        e
    }

    /// A package signed with our key around any description and table.
    fn forge(&self, d: &Description, t: &Table, data: &[u8]) -> PathBuf {
        let json = serde_json::to_vec(d).unwrap();
        let mut b = encode_head(format::MAP, &json, &t.encode(), &self.key).unwrap();
        b.extend(data);
        let p = self.dir.path().join("forged.jmp");
        fs::write(&p, b).unwrap();
        p
    }
}

fn empty(version: &str) -> Manifest {
    Manifest {
        schema: manifest::SCHEMA,
        id: "kazakhstan".into(),
        version: version.into(),
        names: BTreeMap::new(),
        bbox: [46.4, 40.5, 87.3, 55.5],
        min_zoom: 0,
        max_zoom: 14,
        created: manifest::now(),
        sources: vec![SourceRecord::new(&registry::OSM, "261221", None)],
        files: BTreeMap::new(),
    }
}

/// Asks to stop after so many bytes.
struct StopAt(u64, Run, AtomicU64);

impl Control for StopAt {
    fn progress(&self, done: u64, total: u64) {
        assert!(done <= total, "{done} of {total}");
        self.2.store(done, Relaxed);
    }
    fn state(&self) -> Run {
        if self.2.load(Relaxed) >= self.0 {
            self.1
        } else {
            Run::Go
        }
    }
}

#[test]
fn round_trip() {
    let w = World::new();
    let text = b"the same words again and again ".repeat(40_000);
    let dir = w.dataset(
        "1",
        &[
            ("tiles.jgf", &noise(1, 3 << 20)),
            ("graph.jgf", &text),
            ("empty.jgf", b""),
        ],
    );
    let p = w.pack("1", None);
    let info = inspect(&p, &w.trust).unwrap();
    assert_eq!(info.trusted_by.as_deref(), Some("office"));
    assert_eq!((info.needs, info.files.len()), (None, 3));
    assert!(info.bytes < info.unpacked - text.len() as u64 / 2);
    let none = TrustStore::default();
    assert_eq!(inspect(&p, &none).unwrap().trusted_by, None);

    let i = w.install(&p).unwrap();
    assert!(!i.already);
    assert_eq!(
        manifest::verify(&i.path).unwrap(),
        manifest::read(&dir).unwrap()
    );
    // Not switched on, nothing left behind, and a repeat is harmless.
    assert!(!w.b().join("datasets/kazakhstan/current").exists());
    assert_eq!(fs::read_dir(w.b().join("staging")).unwrap().count(), 1);
    assert!(w.install(&p).unwrap().already);
    // The package is not replaced either.
    let again = create(&dir, &p, &w.key, &PackOptions::default(), &());
    assert!(matches!(again, Err(Error::Exists(_))));
}

#[test]
fn another_dataset_under_the_same_name_is_refused() {
    let w = World::new();
    w.dataset("1", &[("tiles.jgf", b"one")]);
    let p = w.pack("1", None);
    w.install(&p).unwrap();
    fs::remove_file(&p).unwrap();
    w.dataset("1", &[("tiles.jgf", b"two")]);
    let e = w.install(&w.pack("1", None)).unwrap_err();
    assert!(matches!(e, Error::Exists(_)), "{e}");
    assert_eq!(fs::read(w.set("b", "1").join("tiles.jgf")).unwrap(), b"one");
}

#[test]
fn a_choice_of_files() {
    let w = World::new();
    let dir = w.dataset("1", &[("tiles.jgf", b"tiles"), ("graph.jgf", b"graph")]);
    let out = w.dir.path().join("x.jmp");
    let mut o = PackOptions {
        files: Some(vec!["tiles.jgf".into()]),
        base: None,
    };
    create(&dir, &out, &w.key, &o, &()).unwrap();
    let i = w.install(&out).unwrap();
    assert_eq!(manifest::verify(&i.path).unwrap().files.len(), 1);
    assert!(!i.path.join("graph.jgf").exists());
    o.files = Some(vec!["../k".into()]);
    let out = w.dir.path().join("y.jmp");
    assert!(create(&dir, &out, &w.key, &o, &()).is_err());
    assert!(!out.exists());
}

#[test]
fn an_update_has_only_the_changes() {
    let w = World::new();
    let old = noise(1, 6 << 20);
    let mut new = old.clone();
    new.splice(2_000_000..2_000_100, noise(2, 5000));
    let same = noise(3, 2 << 20);
    w.dataset("1", &[("tiles.jgf", &old), ("features.jgf", &same)]);
    let dir = w.dataset("2", &[("tiles.jgf", &new), ("features.jgf", &same)]);
    let full = w.pack("1", None);
    let p = w.pack("2", Some("1"));
    let info = inspect(&p, &w.trust).unwrap();
    assert_eq!(info.needs.as_deref(), Some("1"));
    assert!(info.bytes < 700_000, "{}", info.bytes);

    let e = w.install(&p).unwrap_err();
    assert!(matches!(&e, Error::NeedsBase(v) if v == "1"), "{e}");
    let one = w.install(&full).unwrap();
    let two = w.install(&p).unwrap();
    assert_eq!(
        manifest::verify(&two.path).unwrap(),
        manifest::read(&dir).unwrap()
    );
    // An equal file takes no space twice.
    let ino = |d: &Path| fs::metadata(d.join("features.jgf")).unwrap().ino();
    assert_eq!(ino(&one.path), ino(&two.path));
}

#[test]
fn a_damaged_or_other_base_is_noticed() {
    let w = World::new();
    let old = noise(1, 2 << 20);
    let new = [&old[..], b"more"].concat();
    w.dataset("1", &[("tiles.jgf", &old), ("features.jgf", b"same")]);
    w.dataset("2", &[("tiles.jgf", &new), ("features.jgf", b"same")]);
    let full = w.pack("1", None);
    let p = w.pack("2", Some("1"));
    let one = w.install(&full).unwrap().path;
    for name in ["tiles.jgf", "features.jgf"] {
        let good = fs::read(one.join(name)).unwrap();
        let mut bad = good.clone();
        bad[1] ^= 1;
        fs::write(one.join(name), &bad).unwrap();
        let e = w.install(&p).unwrap_err();
        assert!(matches!(e, Error::WrongBase(_)), "{e}");
        assert!(!w.set("b", "2").exists());
        fs::write(one.join(name), &good).unwrap();
    }
    w.install(&p).unwrap();
}

#[test]
fn pauses_continue_and_cancel_cleans_up() {
    let w = World::new();
    let dir = w.dataset(
        "1",
        &[("a.jgf", &noise(1, 3 << 20)), ("b.jgf", &noise(2, 5 << 20))],
    );
    let p = w.pack("1", None);
    let id = inspect(&p, &w.trust).unwrap().id;
    let staged = w.b().join("staging").join(&id);
    let mut last = 0;
    for at in [1 << 20, 4 << 20, 6 << 20] {
        let c = StopAt(at, Run::Pause, AtomicU64::new(0));
        let e = install(&p, &w.b(), &w.trust, &c).unwrap_err();
        assert!(matches!(e, Error::Paused), "{e}");
        let size: u64 = fs::read_dir(&staged)
            .unwrap()
            .map(|f| f.unwrap().metadata().unwrap().len())
            .sum();
        assert!(size > last, "{size} after {last}");
        last = size;
        assert!(!w.set("b", "1").exists());
    }
    // A killed process may leave half a block, and a power failure — holes.
    let part = staged.join("b.jgf.part");
    let len = fs::metadata(&part).unwrap().len();
    let f = fs::OpenOptions::new().write(true).open(&part).unwrap();
    f.set_len(len - 1000).unwrap();
    f.write_all_at(&[0; 5000], 100).unwrap();
    fs::write(staged.join("a.jgf"), b"spoiled").unwrap();
    let c = StopAt(u64::MAX, Run::Go, AtomicU64::new(0));
    let i = install(&p, &w.b(), &w.trust, &c).unwrap();
    assert_eq!(
        manifest::verify(&i.path).unwrap(),
        manifest::read(&dir).unwrap()
    );
    assert!(!staged.exists());

    fs::remove_dir_all(&i.path).unwrap();
    let c = StopAt(1 << 20, Run::Cancel, AtomicU64::new(0));
    let e = install(&p, &w.b(), &w.trust, &c).unwrap_err();
    assert!(matches!(e, Error::Cancelled), "{e}");
    assert!(!staged.exists() && !i.path.exists());

    let c = StopAt(1 << 20, Run::Pause, AtomicU64::new(0));
    install(&p, &w.b(), &w.trust, &c).unwrap_err();
    assert!(staged.exists());
    assert!(discard(&w.b(), "../datasets").is_err());
    discard(&w.b(), &id).unwrap();
    assert!(!staged.exists());

    let out = w.dir.path().join("c.jmp");
    for run in [Run::Pause, Run::Cancel] {
        let c = StopAt(9 << 20, run, AtomicU64::new(0));
        create(&dir, &out, &w.key, &PackOptions::default(), &c).unwrap_err();
        assert!(!out.exists());
    }
}

#[test]
fn one_installation_at_a_time() {
    let w = World::new();
    w.dataset("1", &[("a.jgf", b"data")]);
    let p = w.pack("1", None);
    fs::create_dir_all(w.b().join("staging")).unwrap();
    let f = fs::File::create(w.b().join("staging/lock")).unwrap();
    f.lock().unwrap();
    assert!(matches!(w.install(&p), Err(Error::Busy)));
    drop(f);
    w.install(&p).unwrap();
}

#[test]
fn unknown_and_altered_signatures() {
    let w = World::new();
    w.dataset("1", &[("a.jgf", &noise(1, 100_000))]);
    let p = w.pack("1", None);
    let good = fs::read(&p).unwrap();
    let head = Package::open(&p).unwrap().data as usize;

    let none = TrustStore::default();
    let e = install(&p, &w.b(), &none, &()).unwrap_err();
    assert!(matches!(e, Error::Untrusted(_)) && !w.b().exists(), "{e}");

    // Any change of any byte before the blocks.
    for i in 0..head {
        let mut bad = good.clone();
        bad[i] ^= 0x10;
        fs::write(&p, &bad).unwrap();
        w.refused(&p);
    }
    // The trusted key with somebody else's signature.
    let other = SigningKey::generate(&w.dir.path().join("k2")).unwrap();
    let json = serde_json::to_vec(&Description::new(empty("1"), None)).unwrap();
    let mut b = encode_head(format::MAP, &json, &Table::default().encode(), &other).unwrap();
    b[84..116].copy_from_slice(&w.key.public().0);
    fs::write(&p, &b).unwrap();
    assert!(matches!(w.refused(&p), Error::BadSignature));

    // Every length, and a tail.
    for n in (0..good.len()).step_by(97).chain([good.len() - 1]) {
        fs::write(&p, &good[..n]).unwrap();
        w.refused(&p);
    }
    fs::write(&p, [&good[..], b"x"].concat()).unwrap();
    assert!(matches!(w.refused(&p), Error::Damaged(_)));
    fs::write(&p, [&good[..], &good[..]].concat()).unwrap();
    w.refused(&p);
}

#[test]
fn altered_blocks_never_become_a_dataset() {
    let w = World::new();
    w.dataset(
        "1",
        &[("a.jgf", &noise(1, 400_000)), ("b.jgf", &[7; 90_000])],
    );
    let p = w.pack("1", None);
    let good = fs::read(&p).unwrap();
    let data = Package::open(&p).unwrap().data as usize;
    for i in (data..good.len()).step_by(20_011).chain([good.len() - 1]) {
        let mut bad = good.clone();
        bad[i] ^= 1;
        fs::write(&p, &bad).unwrap();
        let e = w.install(&p).unwrap_err();
        assert!(matches!(e, Error::Damaged(_)), "{e}");
        assert!(!w.set("b", "1").exists());
    }
    // The good one continues from what was accepted.
    fs::write(&p, &good).unwrap();
    manifest::verify(&w.install(&p).unwrap().path).unwrap();
}

/// Even the owner of a trusted key cannot make us write elsewhere.
#[test]
fn hostile_descriptions() {
    let w = World::new();
    w.dataset("1", &[("a.jgf", &noise(1, 100_000))]);
    let p = Package::open(&w.pack("1", None)).unwrap();
    let data = fs::read(w.dir.path().join("1.jmp")).unwrap()[p.data as usize..].to_vec();
    let file = p.map().unwrap().manifest.files["a.jgf"].clone();
    let refused = |change: &dyn Fn(&mut Description, &mut Table)| {
        let (mut d, mut t) = (p.map().unwrap().clone(), p.table.clone());
        change(&mut d, &mut t);
        w.refused(&w.forge(&d, &t, &data)).to_string()
    };
    for bad in [
        "../x",
        "/etc/x",
        "..",
        ".x",
        "a/b",
        "",
        "a\0b",
        "manifest.json",
        "a.part",
    ] {
        refused(&|d, _| d.manifest.files = [(bad.into(), file.clone())].into());
    }
    // The server does not show names over 64 characters.
    let long = "x".repeat(65);
    refused(&|d, _| d.manifest.version = long.clone());
    refused(&|d, _| d.manifest.id = long.clone());
    for bad in ["../2", "", ".", "a/b", "current", &"x".repeat(300)] {
        refused(&|d, _| d.manifest.version = bad.into());
        if bad != "current" {
            refused(&|d, _| d.manifest.id = bad.into());
        }
        refused(&|d, _| {
            d.base = Some(Base {
                version: bad.into(),
                files: BTreeMap::new(),
                same: BTreeMap::new(),
            })
        });
    }
    // Sizes: too large for the blocks, overflowing, too small.
    for bytes in [u64::MAX, file.bytes + 1, file.bytes - 1, 0] {
        refused(&|d, _| d.manifest.files.get_mut("a.jgf").unwrap().bytes = bytes);
    }
    refused(&|d, _| {
        let mut f = file.clone();
        f.bytes = u64::MAX;
        d.manifest.files.insert("b.jgf".into(), f);
    });
    refused(&|d, _| d.manifest.sources[0].license = "none".into());
    refused(&|d, _| d.manifest.sources[0].id = "unknown".into());
    refused(&|_, t| t.refs[0] = 1000);
    refused(&|_, t| t.refs.push(0));
    refused(&|_, t| t.blocks[0].raw = u32::MAX);
    refused(&|_, t| t.blocks[0].raw = 0);
    refused(&|_, t| {
        t.blocks[0].place = Place::Package {
            offset: 5,
            bytes: 9,
        }
    });
    refused(&|_, t| t.blocks[0].place = Place::Base { file: 0, offset: 0 });
    refused(&|_, t| {
        t.blocks[0].place = Place::Base {
            file: 7,
            offset: u64::MAX,
        }
    });
    let e = refused(&|d, _| d.platform = "99.0.0".into());
    assert!(e.contains("99.0.0"), "{e}");
    refused(&|d, _| d.platform = "new".into());
    // And what was not changed is accepted, so the refusals mean something.
    w.install(&w.forge(p.map().unwrap(), &p.table, &data))
        .unwrap();
}

/// A small block that unpacks to much more than it says, and a package that
/// honestly says that it is larger than any disk.
#[test]
fn bombs() {
    let w = World::new();
    w.dataset("1", &[("a.jgf", &[0; 60_000])]);
    let p = Package::open(&w.pack("1", None)).unwrap();
    let bomb = zstd::bulk::compress(&vec![0; 64 << 20], 19).unwrap();
    let (mut d, mut t) = (p.map().unwrap().clone(), Table::default());
    t.blocks.push(crate::format::Block {
        hash: *blake3::hash(&bomb).as_bytes(),
        raw: 60_000,
        place: Place::Package {
            offset: 0,
            bytes: bomb.len() as u32,
        },
    });
    t.refs = vec![0];
    let e = w.install(&w.forge(&d, &t, &bomb)).unwrap_err();
    assert!(
        matches!(&e, Error::Damaged(t) if t.contains("compression")),
        "{e}"
    );
    let staged = w.b().join("staging");
    for e in fs::read_dir(staged).unwrap() {
        let e = e.unwrap().path();
        if e.is_dir() {
            for f in fs::read_dir(e).unwrap() {
                assert!(f.unwrap().metadata().unwrap().len() <= 60_000);
            }
        }
    }

    // 4 bytes of the table for every 64 KiB: 2 million of them are 128 GiB,
    // and as many files as it takes.
    t.blocks[0].raw = 64 << 10;
    let one = 2_000_000u64 * (64 << 10);
    let files = 15;
    t.refs = vec![0; 2_000_000 * files];
    for i in 0..files {
        let mut f = d.manifest.files["a.jgf"].clone();
        f.bytes = one;
        d.manifest.files.insert(format!("b{i:02}.jgf"), f);
    }
    d.manifest.files.remove("a.jgf");
    let e = w.install(&w.forge(&d, &t, &bomb)).unwrap_err();
    assert!(
        matches!(e, Error::NoSpace { need, .. } if need > one * 15),
        "{e}"
    );
}

// ---------------------------------------------------- order of versions --

/// The package again, as if it was made at another time.
fn repacked(w: &World, p: &Path, change: impl Fn(&mut Description)) -> PathBuf {
    let x = Package::open(p).unwrap();
    let mut d = x.map().unwrap().clone();
    change(&mut d);
    let data = fs::read(p).unwrap()[x.data as usize..].to_vec();
    let out = w.forge(&d, &x.table, &data);
    let own = p.with_extension("again.jmp");
    fs::rename(out, &own).unwrap();
    own
}

#[test]
fn old_over_new_needs_a_permission() {
    let w = World::new();
    for v in ["1", "2"] {
        w.dataset(v, &[("a.jgf", v.as_bytes())]);
    }
    let at = |d: &mut Description, t: &str| {
        d.packed = Some(t.into());
        d.manifest.created = t.into();
    };
    let one = repacked(&w, &w.pack("1", None), |d| at(d, "2026-12-01T00:00:00Z"));
    let two = repacked(&w, &w.pack("2", None), |d| at(d, "2026-12-02T00:00:00Z"));
    let region = w.b().join("datasets/kazakhstan");

    // Next to each other in any order while none of them is in use.
    w.install(&one).unwrap();
    manifest::set_current(&region, "1").unwrap();
    let r = Receipt::read(&w.install(&two).unwrap().path).unwrap();
    assert_eq!(r.packed.as_deref(), Some("2026-12-02T00:00:00Z"));
    assert_eq!(r.package, inspect(&two, &w.trust).unwrap().id);
    manifest::set_current(&region, "2").unwrap();

    // Even a version that is still here: "installed" could switch it on.
    let e = w.install(&one).unwrap_err();
    assert!(
        matches!(e, Error::Older { .. }) && e.code() == "older",
        "{e}"
    );
    fs::remove_dir_all(region.join("1")).unwrap();
    assert!(matches!(w.install(&one), Err(Error::Older { .. })));
    assert!(!region.join("1").exists());
    assert!(preview(&one, &w.b(), &w.trust).unwrap().older);
    assert!(!preview(&two, &w.b(), &w.trust).unwrap().older);
    assert!(w.install(&two).unwrap().already, "the same is not older");

    // Packages of 0.2 do not say when they were packed: the time of the build.
    let old = repacked(&w, &one, |d| d.packed = None);
    assert!(matches!(w.install(&old), Err(Error::Older { .. })));
    let o = InstallOptions { allow_older: true };
    install_with(&one, &w.b(), &w.trust, &o, &()).unwrap();
}

#[test]
fn preview_of_a_map() {
    let w = World::new();
    let old = noise(1, 3 << 20);
    let new = [&old[..], b"more"].concat();
    w.dataset(
        "1",
        &[("a.jgf", &old), ("b.jgf", b"same"), ("gone.jgf", b"x")],
    );
    w.dataset(
        "2",
        &[("a.jgf", &new), ("b.jgf", b"same"), ("c.jgf", b"new")],
    );
    let full = w.pack("1", None);
    let p = w.pack("2", Some("1"));
    let v = preview(&p, &w.b(), &w.trust).unwrap();
    assert!(v.installed.is_none() && !v.base_ready && !v.already && v.free > 0);
    assert!(!w.b().exists(), "a preview writes nothing");

    w.install(&full).unwrap();
    manifest::set_current(&w.b().join("datasets/kazakhstan"), "1").unwrap();
    let v = preview(&p, &w.b(), &w.trust).unwrap();
    assert!(v.base_ready && !v.older);
    assert_eq!(v.installed.unwrap().version, "1");
    assert_eq!(v.need, new.len() as u64 + 3);
    let files: Vec<_> = (v.files.iter())
        .map(|f| (f.name.as_str(), f.state, f.new_bytes))
        .collect();
    assert_eq!(files[1], ("b.jgf", FileState::Same, 0));
    assert_eq!(files[2], ("c.jgf", FileState::Added, 3));
    assert_eq!(files[3], ("gone.jgf", FileState::Removed, 0));
    assert_eq!((files[0].0, files[0].1), ("a.jgf", FileState::Changed));
    assert!((4..=(64 << 10)).contains(&files[0].2), "{}", files[0].2);
    w.install(&p).unwrap();
    assert!(preview(&p, &w.b(), &w.trust).unwrap().already);
}

/// What 0.2 wrote and what it reads.
#[test]
fn the_first_format_stays() {
    #[derive(serde::Serialize, serde::Deserialize)]
    struct Before {
        manifest: Manifest,
        platform: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        base: Option<Base>,
    }
    let w = World::new();
    w.dataset("1", &[("a.jgf", &noise(1, 100_000))]);
    let out = w.dir.path().join("new.jmp");
    let about = About {
        region: Some("Қазақстан".into()),
        obtained: Some("2026-12-21T20:21:00Z".into()),
        changes: Some(Changes::default()),
    };
    let set = w.set("a", "1");
    let i = create_with(&set, &out, &w.key, &PackOptions::default(), &about, &()).unwrap();
    assert_eq!(i.region.as_deref(), Some("Қазақстан"));
    assert_eq!(i.obtained, about.obtained);
    assert_eq!(i.changes, None, "there is nothing to compare with");
    assert_eq!(i.bbox, Some([46.4, 40.5, 87.3, 55.5]));
    let b = fs::read(&out).unwrap();
    assert_eq!(b[8..12], 1u32.to_le_bytes());

    // The old program sees its own fields; the old package is read by us.
    let x = Package::open(&out).unwrap();
    let json = serde_json::to_vec(x.map().unwrap()).unwrap();
    let before: Before = serde_json::from_slice(&json).unwrap();
    let json = serde_json::to_vec(&before).unwrap();
    let mut old = encode_head(format::MAP, &json, &x.table.encode(), &w.key).unwrap();
    old.extend(&b[x.data as usize..]);
    let p = w.dir.path().join("old.jmp");
    fs::write(&p, old).unwrap();
    let i = inspect(&p, &w.trust).unwrap();
    assert_eq!(
        (i.kind, i.packed, i.obtained),
        (PackageKind::Map, None, None)
    );
    w.install(&p).unwrap();

    let bad = About {
        region: Some("a\u{7}".into()),
        ..About::default()
    };
    let out = w.dir.path().join("bad.jmp");
    create_with(&set, &out, &w.key, &PackOptions::default(), &bad, &()).unwrap_err();
    assert!(!out.exists());
}

// ---------------------------------------------------------------- layers --

fn definition(id: &str) -> serde_json::Value {
    serde_json::json!({
        "id": id,
        "license": { "id": "CC0-1.0", "redistribute": true },
        "request": { "urls": ["https://example.org/a?keyword=x&key={key}"], "headers": {} },
    })
}

fn layer(w: &World, d: &serde_json::Value, base: Option<u64>, body: &[u8]) -> (String, PathBuf) {
    let id = d["id"].as_str().unwrap().to_owned();
    let head = serde_json::json!({ "schema": 1, "definition": d, "version": 7, "base": base,
        "observed": null, "fetched": 1_800_000_000 });
    let p = w.dir.path().join(format!("{id}.src"));
    fs::write(&p, [head.to_string().as_bytes(), b"\n", body].concat()).unwrap();
    (id, p)
}

fn record(id: &str, base: Option<u64>) -> LayerRecord {
    LayerRecord {
        source: id.into(),
        version: 7,
        base,
        observed: None,
        fetched: 1_800_000_000,
        objects: 10,
        changes: Some(Changes {
            added: 1,
            changed: 2,
            removed: 3,
        }),
        license: "CC0-1.0".into(),
        attribution: "Somebody".into(),
        url: String::new(),
        names: BTreeMap::new(),
    }
}

fn meta() -> LayersMeta {
    LayersMeta {
        id: "live".into(),
        version: "261223".into(),
        ..LayersMeta::default()
    }
}

fn pack_layers(w: &World) -> PathBuf {
    let body: Vec<u8> = (0..9000)
        .flat_map(|i| format!("{{\"put\":{i}}}\n").into_bytes())
        .collect();
    let files = [
        layer(w, &definition("quakes"), None, &body),
        layer(w, &definition("fires"), Some(6), &noise(5, 90_000)),
    ];
    let records = [record("quakes", None), record("fires", Some(6))];
    let out = w.dir.path().join("live.jmp");
    create_layers(&files, &records, &meta(), &out, &w.key, &()).unwrap();
    out
}

#[test]
fn layers_round_trip() {
    let w = World::new();
    let p = pack_layers(&w);
    let i = inspect(&p, &w.trust).unwrap();
    assert_eq!((i.kind, i.dataset.as_str()), (PackageKind::Layers, "live"));
    assert_eq!(i.obtained.as_deref(), Some("2027-01-15T08:00:00Z"));
    assert_eq!((i.layers[1].base, i.changes), (Some(6), None));
    assert_eq!(i.sources[0].license, "CC0-1.0");

    let staging = w.b().join("staging");
    let u = unpack_layers(&p, &staging, &w.trust, &()).unwrap();
    for (f, s) in u.files.iter().zip(["quakes", "fires"]) {
        assert_eq!(
            f.file_name().unwrap().to_str().unwrap(),
            format!("{s}.jsonl")
        );
        let source = w.dir.path().join(format!("{s}.src"));
        assert_eq!(fs::read(f).unwrap(), fs::read(source).unwrap());
    }
    // Again, over what is ready and spoiled.
    fs::write(&u.files[0], b"spoiled").unwrap();
    let u = unpack_layers(&p, &staging, &w.trust, &()).unwrap();
    assert!(fs::metadata(&u.files[0]).unwrap().len() > 1000);
    u.remove().unwrap();
    assert_eq!(fs::read_dir(&staging).unwrap().count(), 1, "only the lock");

    // One kind is never taken for the other.
    assert_eq!(w.install(&p).unwrap_err().code(), "wrong_kind");
    assert_eq!(
        preview(&p, &w.b(), &w.trust).unwrap_err().code(),
        "wrong_kind"
    );
    w.dataset("1", &[("a.jgf", b"x")]);
    let e = unpack_layers(&w.pack("1", None), &staging, &w.trust, &()).unwrap_err();
    assert_eq!(e.code(), "wrong_kind");
}

#[test]
fn altered_layers() {
    let w = World::new();
    let p = pack_layers(&w);
    let good = fs::read(&p).unwrap();
    let data = Package::open(&p).unwrap().data as usize;
    let staging = w.dir.path().join("s");
    let open = |p: &Path| unpack_layers(p, &staging, &w.trust, &()).unwrap_err();
    for i in 0..data {
        let mut bad = good.clone();
        bad[i] ^= 0x10;
        fs::write(&p, &bad).unwrap();
        open(&p);
        assert!(!staging.exists(), "byte {i}: something was written");
    }
    for n in (0..good.len()).step_by(997).chain([good.len() - 1]) {
        fs::write(&p, &good[..n]).unwrap();
        open(&p);
    }
    // The next format, honestly signed.
    let x = [&good[..8], &3u32.to_le_bytes(), &good[12..]].concat();
    fs::write(&p, x).unwrap();
    assert!(matches!(open(&p), Error::Format(3)));
    // A signed map does not become layers by a change of the number.
    w.dataset("1", &[("a.jgf", b"x")]);
    let mut map = fs::read(w.pack("1", None)).unwrap();
    map[8] = 2;
    fs::write(&p, map).unwrap();
    assert!(matches!(open(&p), Error::BadSignature));
    fs::write(&p, &good).unwrap();
    let e = unpack_layers(&p, &staging, &TrustStore::default(), &()).unwrap_err();
    assert!(matches!(e, Error::Untrusted(_)));
    assert!(!staging.exists());

    // Blocks: every one of them is damaged in turn.
    for i in (data..good.len()).step_by(3001).chain([good.len() - 1]) {
        let mut bad = good.clone();
        bad[i] ^= 1;
        fs::write(&p, &bad).unwrap();
        assert!(matches!(open(&p), Error::Damaged(_)));
    }
}

/// Descriptions with a right signature that promise something else.
#[test]
fn hostile_layers() {
    let w = World::new();
    let p = pack_layers(&w);
    let x = Package::open(&p).unwrap();
    let data = fs::read(&p).unwrap()[x.data as usize..].to_vec();
    let staging = w.dir.path().join("s");
    let forged = |change: &dyn Fn(&mut serde_json::Value)| {
        let mut d = serde_json::to_value(x.layers().unwrap()).unwrap();
        change(&mut d);
        let json = serde_json::to_vec(&d).unwrap();
        let mut b = encode_head(format::LAYERS, &json, &x.table.encode(), &w.key).unwrap();
        b.extend(&data);
        let p = w.dir.path().join("forged.jmp");
        fs::write(&p, b).unwrap();
        unpack_layers(&p, &staging, &w.trust, &())
    };
    let rename = |d: &mut serde_json::Value, to: &str| {
        d["layers"][0]["source"] = to.into();
        let f = d["files"].as_object_mut().unwrap();
        let x = f.remove("quakes.jsonl").unwrap();
        f.insert(format!("{to}.jsonl"), x);
    };
    for bad in [
        "../x",
        "/etc/x",
        "",
        "a/b",
        "A",
        "a.b",
        "a\0",
        &"x".repeat(49),
    ] {
        forged(&|d| rename(d, bad)).unwrap_err();
    }
    for bad in ["../x", "", ".x", "a/b"] {
        forged(&|d| d["id"] = bad.into()).unwrap_err();
        forged(&|d| d["version"] = bad.into()).unwrap_err();
    }
    forged(&|d| d["kind"] = "map".into()).unwrap_err();
    forged(&|d| d["packed"] = "yesterday".into()).unwrap_err();
    forged(&|d| d["bbox"] = serde_json::json!([10, 0, 5, 1])).unwrap_err();
    forged(&|d| d["layers"][0]["base"] = 8.into()).unwrap_err();
    forged(&|d| d["files"]["extra.jsonl"] = d["files"]["quakes.jsonl"].clone()).unwrap_err();
    forged(&|d| d["files"]["quakes.jsonl"]["bytes"] = u64::MAX.into()).unwrap_err();
    let e = forged(&|d| d["platform"] = "99.0.0".into()).unwrap_err();
    assert_eq!(e.code(), "platform_too_old");
    assert!(!staging.exists(), "nothing was written until now");
    // The file inside is of another version than the description says.
    forged(&|d| d["layers"][0]["version"] = 8.into()).unwrap_err();
    forged(&|_| ()).unwrap();
}

#[test]
fn no_secrets_and_no_forbidden_data_in_packages() {
    let w = World::new();
    let out = w.dir.path().join("x.jmp");
    let pack = |change: &dyn Fn(&mut serde_json::Value)| {
        let mut d = definition("quakes");
        change(&mut d);
        let files = [layer(&w, &d, None, b"")];
        let r = create_layers(
            &files,
            &[record("quakes", None)],
            &meta(),
            &out,
            &w.key,
            &(),
        );
        let _ = fs::remove_file(&out);
        r.map(|_| ()).map_err(|e| e.to_string())
    };
    pack(&|_| ()).unwrap();
    pack(&|d| d["request"]["headers"]["X-Api-Key"] = "{key}".into()).unwrap();
    pack(&|d| d["request"] = serde_json::Value::Null).unwrap();
    for (name, v) in [
        ("X-Api-Key", "abc"),
        ("Authorization", "Bearer abc"),
        ("cookie", "a=b"),
    ] {
        let e = pack(&|d| d["request"]["headers"][name] = v.into()).unwrap_err();
        assert!(e.contains("secret") && !e.contains("abc"), "{e}");
    }
    for url in [
        "https://u:abc@example.org/",
        "https://example.org/a?appid=abc",
        "https://example.org/a?x=1&api_key=abc",
        "https://example.org/a?access_token=abc#x",
    ] {
        let e = pack(&|d| d["request"]["urls"][0] = url.into()).unwrap_err();
        assert!(e.contains("secret") && !e.contains("abc"), "{e}");
    }
    let e = pack(&|d| d["license"]["redistribute"] = false.into()).unwrap_err();
    assert!(e.contains("license"), "{e}");
    // Only the files of the layers.
    let files = [
        layer(&w, &definition("quakes"), None, b""),
        ("other".into(), w.dir.path().join("k")),
    ];
    create_layers(
        &files,
        &[record("quakes", None)],
        &meta(),
        &out,
        &w.key,
        &(),
    )
    .unwrap_err();
    create_layers(
        &files[1..],
        &[record("other", None)],
        &meta(),
        &out,
        &w.key,
        &(),
    )
    .unwrap_err();
    assert!(!out.exists());
}
