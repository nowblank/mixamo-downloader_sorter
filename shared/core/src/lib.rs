//! What Mixamo Downloader Sorter does, without a window.
//!
//! The ways of working with Mixamo (its addresses, the export and its status, packs and rig folders) come from
//! UnderFusion's Mixamo Downloader, MIT license: <https://github.com/UnderFusion/mixamo-downloader>

pub mod browser;
pub mod names;
pub mod stop;

/// Mixamo's address.
pub const SITE: &str = "https://www.mixamo.com";
