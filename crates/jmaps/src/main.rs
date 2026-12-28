//! `jmaps`: downloads sources, builds and checks datasets, runs the server.

mod batch;
mod data;
mod ground;
mod help;
mod jobs;
mod know;
mod light;
mod moon;
mod osm;
mod package;
mod pictures;
mod regions;
mod repack;
mod server;
mod split;
mod webcams;
mod world;

use clap::{Parser, Subcommand};
use clitext::{Lang, tr};
use maps_server::Mode;
use std::path::PathBuf;
use std::process::ExitCode;

#[derive(Parser)]
#[command(name = "jmaps", version, about = "Jafari Maps command line")]
struct Cli {
    /// Directory with `sources/` and `datasets/`.
    #[arg(long, global = true, env = "JMAPS_DATA", default_value = "data")]
    data: PathBuf,
    /// Where this installation is: online, on-premise or air-gapped. In
    /// air-gapped mode nothing here opens a connection to the internet.
    #[arg(long, global = true, env = "JMAPS_MODE", default_value = "on-premise")]
    mode: Mode,
    /// Language of messages and help; by default that of the locale. JSON,
    /// codes of errors and the journal of the server do not depend on it.
    #[arg(long, global = true, env = "JMAPS_LANG", value_enum)]
    lang: Option<Lang>,
    #[command(subcommand)]
    command: Command,
}

/// Every command that downloads calls this first, before it makes a client.
fn may_connect(mode: Mode) -> anyhow::Result<()> {
    anyhow::ensure!(
        mode != Mode::AirGapped,
        tr!(
            kk: "бұл орнату оқшауланған (air-gapped, JMAPS_MODE): мұнда ештеңе жүктелмейді. Картаны интернет бар жерде жинап, пакет түрінде әкеліңіз: онда `jmaps package create`, мұнда `jmaps package install`",
            ru: "эта установка изолирована (air-gapped, JMAPS_MODE): здесь ничего не загружается. Соберите карту там, где есть интернет, и привезите пакетом: там `jmaps package create`, здесь `jmaps package install`",
            en: "this installation is air-gapped (JMAPS_MODE): nothing is downloaded here. Build the map where there is internet and bring it as a package: `jmaps package create` there, `jmaps package install` here")
    );
    Ok(())
}

#[derive(Subcommand)]
enum Command {
    /// List the regions of the world.
    Regions,
    /// Download what goes with the map of a region: the overview of the world,
    /// heights, more sources. The map itself is brought with `import`.
    Fetch(data::Fetch),
    /// Take files of a source that were downloaded elsewhere.
    Import(data::Import),
    /// Build a dataset from downloaded files and make it current.
    Build(data::Build),
    /// Say which part of the world a built dataset answers for.
    Territory(world::Outline),
    /// Build the overview of the world that lies under all countries.
    Base(world::Base),
    /// Give a built dataset the finished heights of another one of the same
    /// region. Nothing else of it is built again.
    Terrain(world::Heights),
    /// Make the countries of the world from a planet file, batch by batch.
    #[command(subcommand)]
    World(batch::World),
    /// Keep the map of a region up to date with OpenStreetMap.
    #[command(subcommand)]
    Osm(osm::Osm),
    /// The map of the Moon: download open data, build, check.
    Moon(moon::Moon),
    /// Show what changed on the map between two built versions.
    Diff {
        region: String,
        old: String,
        new: String,
        #[arg(long)]
        json: bool,
    },
    /// List built datasets.
    List,
    /// Check all files of a dataset against its manifest and their checksums.
    Verify {
        region: String,
        #[arg(long)]
        version: Option<String>,
    },
    /// Switch a region to another built version; a running server follows.
    Use { region: String, version: String },
    /// Make finished datasets smaller, in a data directory of their own: tiles
    /// that can be made of the objects are left out, heights are packed denser.
    /// Everything is compared with the old files. After a break the same
    /// command goes on.
    Repack(repack::Repack),
    /// Signed map packages (.jmp): to carry maps and updates between servers.
    #[command(subcommand)]
    Package(package::Package),
    /// Make a file of pictures for the map out of a satellite mosaic; the
    /// server takes it in the Data Center.
    Pictures(pictures::Pictures),
    /// Make a light copy of a detailed country, in a data directory of its own:
    /// the map for small scales, all settlements, the places the world knows
    /// and routes along the main roads.
    Light(light::Light),
    /// Put together the base of knowledge that answers of Jafari Nano quote:
    /// facts of Wikidata and articles of Wikipedia from ZIM files.
    Know(know::Know),
    /// Copy the photographs of an installed source as WebP: four times
    /// smaller. Needs ffmpeg with libwebp; the server does not.
    SmallerPictures(pictures::Smaller),
    /// Run the server.
    Serve(Box<server::Serve>),
    /// Maintain the server's own database.
    #[command(subcommand)]
    State(server::State),
}

fn main() -> ExitCode {
    batch::follow_parent();
    clitext::start(help::TEXTS, run)
}

fn run(cli: Cli) -> anyhow::Result<()> {
    match cli.command {
        Command::Regions => data::regions(),
        Command::Fetch(o) => {
            may_connect(cli.mode)?;
            data::fetch(&cli.data, &o)
        }
        Command::Import(o) => data::import(&cli.data, &o),
        Command::Build(o) => data::build(&cli.data, &o),
        Command::Territory(o) => world::territory(&cli.data, &o),
        Command::Base(o) => world::base(&cli.data, &o),
        Command::Terrain(o) => world::heights(&cli.data, &o),
        Command::World(w) => batch::run(&cli.data, w, || may_connect(cli.mode)),
        Command::Osm(o) => osm::run(&cli.data, &o, || may_connect(cli.mode)),
        Command::Moon(o) => moon::run(&cli.data, &o, || may_connect(cli.mode)),
        Command::Diff {
            region,
            old,
            new,
            json,
        } => data::diff(&cli.data, &region, &old, &new, json),
        Command::List => data::list(&cli.data),
        Command::Verify { region, version } => data::verify(&cli.data, &region, version),
        Command::Use { region, version } => {
            geobuild::manifest::set_current(&data::region_dir(&cli.data, &region)?, &version)
        }
        Command::SmallerPictures(o) => pictures::smaller(&o),
        Command::Light(o) => light::run(&cli.data, &o),
        Command::Know(o) => know::run(&cli.data, &o),
        Command::Repack(o) => repack::run(&cli.data, &o),
        Command::Pictures(o) => pictures::make(&o),
        Command::Package(p) => package::run(&cli.data, p),
        Command::Serve(s) => server::serve(cli.data, cli.mode, *s),
        Command::State(s) => server::state(cli.data, s),
    }
}
