use clap::Parser;
use std::path::PathBuf;

mod style;
use style::get_style;

#[derive(Parser)]
#[command(about, version = concat!(env!("CARGO_PKG_VERSION"), " built on ", env!("BUILD_TIME")), styles = get_style())]
pub struct Args {
    pub file: PathBuf,
}
