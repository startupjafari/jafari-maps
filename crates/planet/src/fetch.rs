//! Loading, with a plan before it.
//!
//! The transfer itself, with resuming and sums, is that of `geosource`. Here is
//! what archives of other bodies need: products instead of regions, few
//! connections, and a name that says nothing about who asks.
//!
//! ```no_run
//! # use planet::{catalog::{self, Tier}, fetch};
//! # fn main() -> anyhow::Result<()> {
//! let root = std::path::Path::new("/data/moon/sources");
//! let client = fetch::client();
//! let plan = fetch::plan(Some(&client), root, &catalog::select("moon", Tier::Small, &[]))?;
//! println!("{} bytes of {}", plan.missing(), plan.bytes());
//! let agreed = plan.missing(); // after a yes
//! fetch::fetch(&client, root, &plan, Some(agreed), &|_, _, _| {})?;
//! # Ok(()) }
//! ```

use crate::catalog::{Product, Sum};
use crate::check::{self, State};
use anyhow::{Context, Result, bail};
use geosource::fetch::{self, Remote};
pub use geosource::fetch::{Client, FREE_LIMIT, FetchError};
use std::path::Path;

/// Files loaded at once: the archives are small public servers.
const AT_ONCE: usize = 2;
/// Told to the servers.
const NAME: &str = "planetary-data-loader/1.0";

pub fn client() -> Client {
    Client::called(NAME)
}

#[derive(Clone, Debug)]
pub struct Item {
    pub product: &'static Product,
    /// With the sizes of now.
    pub files: Vec<Remote>,
    /// Bytes that are not here yet.
    pub missing: u64,
}

impl Item {
    pub fn bytes(&self) -> u64 {
        self.files.iter().map(|f| f.bytes).sum()
    }
}

#[derive(Clone, Debug, Default)]
pub struct Plan {
    pub items: Vec<Item>,
}

impl Plan {
    pub fn bytes(&self) -> u64 {
        self.items.iter().map(Item::bytes).sum()
    }

    /// What will come through the net.
    pub fn missing(&self) -> u64 {
        self.items.iter().map(|i| i.missing).sum()
    }
}

/// How much there is to load. Without a client nothing is asked, and files that
/// change every day count with their size in the catalog. Files are judged by
/// their length here; [`fetch`] reads them.
pub fn plan(client: Option<&Client>, root: &Path, products: &[&'static Product]) -> Result<Plan> {
    let mut items = Vec::new();
    for &product in products {
        let mut files = Vec::new();
        let mut missing = 0;
        for f in product.files {
            let bytes = match (f.sum, client) {
                (Sum::Changing, Some(c)) => c.size_of(f.url)?,
                _ => f.bytes,
            };
            let path = check::path(root, product, f);
            let size = |p: &Path| p.metadata().map_or(0, |m| m.len());
            if size(&path) != bytes {
                let part = size(&path.with_file_name(format!("{}.part", f.name)));
                missing += if part > bytes { bytes } else { bytes - part };
            }
            files.push(check::remote(f, bytes));
        }
        items.push(Item {
            product,
            files,
            missing,
        });
    }
    Ok(Plan { items })
}

/// Product, its bytes that are here, and its bytes in all.
pub type Progress<'a> = &'a (dyn Fn(&Product, u64, u64) + Sync);

/// Loads what is missing or damaged. Over [`FREE_LIMIT`] the caller repeats
/// [`Plan::missing`] in `confirmed`, as a sign that somebody has agreed. What
/// does not fit the catalog is deleted and is an error; products that were
/// finished before it stay.
pub fn fetch(
    client: &Client,
    root: &Path,
    plan: &Plan,
    confirmed: Option<u64>,
    progress: Progress,
) -> Result<()> {
    let bytes = plan.missing();
    if bytes > FREE_LIMIT && confirmed.is_none_or(|c| c < bytes) {
        return Err(FetchError::NeedsConfirmation { bytes }.into());
    }
    std::fs::create_dir_all(root).with_context(|| root.display().to_string())?;
    fetch::check_space(root, bytes)?;
    for item in &plan.items {
        one(client, root, item, progress).with_context(|| item.product.id.to_owned())?;
    }
    Ok(())
}

fn one(client: &Client, root: &Path, item: &Item, progress: Progress) -> Result<()> {
    let p = item.product;
    let Some(source) = p.source() else {
        return Err(FetchError::UnknownSource(p.source.into()).into());
    };
    let total = item.bytes();
    let dir = check::dir(root, p);
    let before = check::product(root, p)?;
    let here = |((_, s), r): (&(_, State), &Remote)| match s {
        State::Whole(l) => l.bytes == r.bytes,
        _ => false,
    };
    if before.iter().zip(&item.files).all(here) {
        progress(p, total, total);
        if !dir.join(check::SUMS).exists() {
            check::write_sums(&dir, &before)?;
        }
        return Ok(());
    }
    // A damaged file of the right length would pass where no sum is published.
    for (f, s) in &before {
        if matches!(s, State::Damaged(_)) {
            std::fs::remove_file(dir.join(f.name))?;
        }
    }
    let plan = fetch::Plan {
        source,
        region: p.body.into(),
        version: p.version.into(),
        files: item.files.clone(),
    };
    // The whole plan was agreed to; a damaged file may add to it.
    let report = |done, all| progress(p, done, all);
    fetch::download_into(client, &plan, &dir, AT_ONCE, Some(total), &report)?;
    // What is new now is the measure of later checks.
    check::forget_sums(&dir)?;
    let after = check::product(root, p)?;
    for (f, s) in &after {
        if let State::Damaged(why) = s {
            std::fs::remove_file(dir.join(f.name))?;
            bail!("{}: {why}; the file was discarded", f.name);
        }
    }
    check::write_sums(&dir, &after)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::{self, File, Tier};
    use crate::check::tests::made_up;

    static FILES: &[File] = &[
        File {
            name: "a.tab",
            url: "https://127.0.0.1:1/a.tab",
            bytes: 3,
            sum: Sum::Unpublished,
        },
        File {
            name: "b.tab",
            url: "https://127.0.0.1:1/b.tab",
            bytes: 10,
            sum: Sum::Changing,
        },
    ];
    static PRODUCT: Product = made_up(FILES);

    #[test]
    fn a_plan_counts_what_is_here_and_what_is_begun() {
        let tmp = tempfile::tempdir().unwrap();
        let count = || {
            let p = plan(None, tmp.path(), &[&PRODUCT]).unwrap();
            (p.missing(), p.bytes())
        };
        assert_eq!(count(), (13, 13));
        let here = tmp.path().join("test");
        std::fs::create_dir(&here).unwrap();
        std::fs::write(here.join("a.tab"), "abc").unwrap();
        std::fs::write(here.join("b.tab.part"), "1234").unwrap();
        assert_eq!(count(), (6, 13));
        std::fs::write(here.join("b.tab"), "0123456789").unwrap();
        assert_eq!(count(), (0, 13));
    }

    #[test]
    fn whole_products_need_no_net_and_get_their_sums() {
        let tmp = tempfile::tempdir().unwrap();
        let here = tmp.path().join("test");
        std::fs::create_dir(&here).unwrap();
        std::fs::write(here.join("a.tab"), "abc").unwrap();
        std::fs::write(here.join("b.tab"), "0123456789").unwrap();
        let p = plan(None, tmp.path(), &[&PRODUCT]).unwrap();
        fetch(&client(), tmp.path(), &p, None, &|_, _, _| {}).unwrap();
        assert!(here.join(check::SUMS).is_file());
        assert!(check::is_whole(tmp.path(), &PRODUCT).unwrap());
    }

    #[test]
    fn a_large_plan_waits_for_a_yes() {
        let tmp = tempfile::tempdir().unwrap();
        let all = catalog::select("moon", Tier::Standard, &[]);
        let p = plan(None, tmp.path(), &all).unwrap();
        for yes in [None, Some(p.missing() - 1)] {
            let e = fetch(&client(), tmp.path(), &p, yes, &|_, _, _| {}).unwrap_err();
            let e = e.downcast_ref::<FetchError>();
            assert!(matches!(e, Some(FetchError::NeedsConfirmation { .. })));
        }
        assert_eq!(std::fs::read_dir(tmp.path()).unwrap().count(), 0);
    }
}
