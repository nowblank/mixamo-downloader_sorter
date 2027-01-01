//! Starts Mixamo Downloader Sorter on Windows.
#![windows_subsystem = "windows"]

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    mds_window::run(mds_windows::this_pc())
}

#[cfg(not(windows))]
fn main() {
    eprintln!("This is the Windows version. Use the one for your own system.");
}
