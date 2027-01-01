//! Starts Mixamo Downloader Sorter on a Mac.

#[cfg(target_os = "macos")]
fn main() -> std::process::ExitCode {
    mds_window::run(mds_mac::this_pc())
}

#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!("This is the Mac version. Use the one for your own system.");
}
