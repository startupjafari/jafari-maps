//! `ask build FROM TO ru=FILE.zim ...`, or `ask BASE LANG` and questions on the input.
use std::io::BufRead;
use std::path::Path;
fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    if a[0] == "build" {
        let zims: Vec<_> = a[3..]
            .iter()
            .filter_map(|x| x.split_once('='))
            .map(|(l, f)| (l.to_owned(), f.into()))
            .collect();
        println!(
            "{}",
            know::build(Path::new(&a[1]), &zims, Path::new(&a[2]))?
        );
        return Ok(());
    }
    let k = know::Know::open(Path::new(&a[0]))?;
    for l in std::io::stdin().lock().lines() {
        let l = l?;
        let t = std::time::Instant::now();
        let r = k.ask(&l, &a[1], None)?;
        println!("{l}\n   {} ms", t.elapsed().as_millis());
        if std::env::var_os("NEAR").is_some() {
            println!(
                "   near: {}",
                r.as_ref().map(|a| a.near.join(" ")).unwrap_or_default()
            );
        }
        if let Some(r) = r {
            let v: Vec<String> = r
                .values
                .iter()
                .map(|v| {
                    format!(
                        "{} {}",
                        v.name.as_deref().unwrap_or(""),
                        v.value.as_ref().map(|x| x.to_string()).unwrap_or_default()
                    )
                })
                .collect();
            println!(
                "   {} {:.2} [{}] {:?} | {}",
                r.is,
                r.sure,
                r.subject.name,
                v,
                r.said.join(" ").chars().take(420).collect::<String>()
            );
        }
    }
    Ok(())
}
