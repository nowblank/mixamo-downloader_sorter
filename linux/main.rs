//! Starts Mixamo Downloader Sorter on Linux.

#[cfg(target_os = "linux")]
fn main() -> std::process::ExitCode {
    mds_window::run(mds_linux::this_pc())
}

#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("This is the Linux version. Use the one for your own system.");
}
