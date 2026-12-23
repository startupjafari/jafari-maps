//! `jmaps`: downloads sources, builds and checks datasets, runs the server.

mod data;
mod server;

use clap::{Parser, Subcommand};
use std::path::PathBuf;

#[derive(Parser)]
#[command(name = "jmaps", version, about = "Jafari Maps command line")]
struct Cli {
    /// Directory with `sources/` and `datasets/`.
    #[arg(long, global = true, env = "JMAPS_DATA", default_value = "data")]
    data: PathBuf,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// List regions that can be downloaded.
    Regions,
    /// Download the newest source files of a region.
    Fetch {
        region: String,
        /// Download the heights of the country (Copernicus DEM, gigabytes)
        /// instead of its map.
        #[arg(long)]
        terrain: bool,
        /// Accept a download of up to this many megabytes. Larger plans than
        /// 100 MB are refused without it.
        #[arg(long, value_name = "MB")]
        confirm_mb: Option<u64>,
    },
    /// Build a dataset from downloaded files and make it current.
    Build {
        region: String,
        /// Version of the source files; the newest downloaded by default.
        #[arg(long)]
        version: Option<String>,
        /// Rebuild only these parts; the others must exist already.
        #[arg(long, value_enum, value_delimiter = ',')]
        only: Vec<data::Part>,
        #[arg(long, default_value_t = 14, value_parser = clap::value_parser!(u8).range(6..=16))]
        max_zoom: u8,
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
    /// Run the server.
    Serve(server::Serve),
    /// Maintain the server's own database.
    #[command(subcommand)]
    State(server::State),
}

fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    match cli.command {
        Command::Regions => data::regions(),
        Command::Fetch {
            region,
            terrain,
            confirm_mb,
        } => data::fetch(&cli.data, &region, terrain, confirm_mb),
        Command::Build {
            region,
            version,
            only,
            max_zoom,
        } => data::build(&cli.data, &region, version, &only, max_zoom),
        Command::List => data::list(&cli.data),
        Command::Verify { region, version } => data::verify(&cli.data, &region, version),
        Command::Use { region, version } => {
            geobuild::manifest::set_current(&data::region_dir(&cli.data, &region)?, &version)
        }
        Command::Serve(s) => server::serve(cli.data, s),
        Command::State(s) => server::state(cli.data, s),
    }
}
