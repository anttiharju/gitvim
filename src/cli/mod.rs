use clap::Parser;
use std::path::PathBuf;

mod style;
use style::get_style;

#[derive(Parser)]
#[command(about, version, styles = get_style())]
pub struct Args {
    pub file: PathBuf,
}
