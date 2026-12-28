//! The base of knowledge of Jafari Nano, see [`know`](::know).

use anyhow::{Context, Result, ensure};
use std::path::{Path, PathBuf};

#[derive(clap::Args)]
pub struct Know {
    /// Subjects with their facts, a line of JSON each (`tools/know`).
    #[arg(long, value_name = "FILE")]
    pub facts: PathBuf,
    /// Articles: `ru=FILE.zim`, the fullest first.
    #[arg(long = "articles", value_name = "LANG=FILE", required = true)]
    pub articles: Vec<String>,
}

pub fn run(data: &Path, o: &Know) -> Result<()> {
    let articles = o
        .articles
        .iter()
        .map(|a| {
            let (lang, file) = a
                .split_once('=')
                .context("articles are given as ru=FILE.zim")?;
            let file = PathBuf::from(file);
            ensure!(file.is_file(), "{}", file.display());
            Ok((lang.to_owned(), file))
        })
        .collect::<Result<Vec<_>>>()?;
    let dir = data.join("know");
    std::fs::create_dir_all(&dir)?;
    let to = dir.join("know.sqlite");
    let n = ::know::build(&o.facts, &articles, &to)?;
    println!("{}: {n}", to.display());
    Ok(())
}
