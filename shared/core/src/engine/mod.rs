//! Downloads from Mixamo.
//!
//! - Mixamo runs one export at a time for a character, so exports go one after another. Everything around them runs side
//!   by side: details of the next animations are fetched ahead, and finished files download while the next export runs.
//! - What is already on the disk is found before anything is asked, so a run over a complete folder takes seconds.
//! - A file is written beside its place first and then renamed, so a cut-off download never looks like a finished one.

mod export;
mod gifs;
mod pool;
mod readme;
mod run;
mod start;

pub use gifs::fix_gifs;
pub use run::download_all;
pub use start::{forget_list, log_file};

use crate::stop::Stop;
use crate::web::{Renew, Token, Web};
use std::path::PathBuf;
use std::sync::Arc;

/// What a run is asked to do.
#[derive(Clone)]
pub struct Job {
    /// Mixamo's address. Tests put in their own.
    pub site: String,
    pub token: Token,
    /// Empty for the main character of the account.
    pub character: String,
    pub folder: PathBuf,
    /// Bones of the character: 65 with fingers, 25 without.
    pub rig: u32,
    pub into_categories: bool,
    /// Where the saved animation list and the log are.
    pub data_dir: PathBuf,
    pub stop: Stop,
    pub renew: Option<Renew>,
    pub tell: Tell,
}

pub type Tell = Arc<dyn Fn(Progress) + Send + Sync>;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stats {
    pub downloaded: usize,
    pub had: usize,
    pub sorted: usize,
    pub failed: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Progress {
    List { page: u64, pages: u64, count: usize },
    Checking { done: usize, total: usize },
    /// What is there is known now, and this many are left to download.
    Checked { stats: Stats, left: usize },
    /// Trying what failed once more.
    Again(usize),
    Exporting(String),
    Saved { name: String, bytes: usize },
    Failed { name: String, why: String, again: bool },
    Stats { stats: Stats, done: usize, total: usize },
    Gifs { stats: Stats, done: usize, total: usize },
    Sorting { library: String, done: usize, total: usize },
    Character(String),
    Log(String),
}

/// How a run ended.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Outcome {
    pub stats: Stats,
    /// What still failed, with the reason.
    pub problems: Vec<String>,
}

/// Whether Mixamo accepts this login. Also true when Mixamo can't be reached, because then nothing is known against it.
pub fn login_works(site: &str, token: &str) -> bool {
    let web = Web::new(site, Token::new(token), Stop::new(), None, |_| {});
    !matches!(export::main_character(&web), Err(crate::web::Error::Fatal(_)))
}
