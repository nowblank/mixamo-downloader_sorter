//! Starts the browser with two private pipes: it reads commands from file 3 and answers on file 4, as Chromium's
//! `--remote-debugging-pipe` asks.

use std::ffi::OsString;
use std::io::{self, PipeReader, PipeWriter};
use std::path::Path;

/// A browser the app started.
pub trait Running: Send {
    fn has_ended(&mut self) -> bool;
    /// Asks it to close, the way a person would.
    fn ask_to_close(&mut self);
    /// Ends it without asking.
    fn end(&mut self);
}

pub struct Piped {
    pub commands: PipeWriter,
    pub answers: PipeReader,
    pub running: Box<dyn Running>,
}

struct Child(std::process::Child);

impl Running for Child {
    fn has_ended(&mut self) -> bool {
        !matches!(self.0.try_wait(), Ok(None))
    }

    #[cfg(unix)]
    fn ask_to_close(&mut self) {
        if !self.has_ended() {
            // SAFETY: only sends a signal, and the child hasn't been waited for, so the number is still its own.
            unsafe { libc::kill(self.0.id() as i32, libc::SIGTERM) };
        }
    }

    #[cfg(windows)]
    fn ask_to_close(&mut self) {
        windows::close_windows_of(self.0.id());
    }

    fn end(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Starts the browser without any connection to it, like opening it by hand.
pub fn start_plain(program: &Path, args: &[OsString]) -> io::Result<Box<dyn Running>> {
    let child = quiet(std::process::Command::new(program).args(args)).spawn()?;
    Ok(Box::new(Child(child)))
}

fn quiet(c: &mut std::process::Command) -> &mut std::process::Command {
    use std::process::Stdio;
    c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
}

#[cfg(unix)]
pub fn start_piped(program: &Path, args: &[OsString]) -> io::Result<Piped> {
    use std::os::fd::AsRawFd;
    use std::os::unix::process::CommandExt;

    let (theirs_in, commands) = io::pipe()?;
    let (answers, theirs_out) = io::pipe()?;
    let (from, to) = (theirs_in.as_raw_fd(), theirs_out.as_raw_fd());
    let mut command = std::process::Command::new(program);
    command.args(args);
    // SAFETY: between fork and exec only dup2, fcntl and close-on-exec changes happen, which are allowed there.
    unsafe {
        command.pre_exec(move || {
            // The pipes may already have the numbers 3 and 4, so first move them out of the way.
            let (a, b) = (libc::fcntl(from, libc::F_DUPFD_CLOEXEC, 10), libc::fcntl(to, libc::F_DUPFD_CLOEXEC, 10));
            if a < 0 || b < 0 || libc::dup2(a, 3) < 0 || libc::dup2(b, 4) < 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let child = quiet(&mut command).spawn()?;
    Ok(Piped { commands, answers, running: Box::new(Child(child)) })
}

#[cfg(windows)]
pub use windows::start_piped;

#[cfg(windows)]
mod windows {
    use super::{Piped, Running};
    use std::ffi::{OsStr, OsString};
    use std::io;
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use std::path::Path;
    use std::process::Command;
    use windows_sys::Win32::Foundation::{HANDLE, HANDLE_FLAG_INHERIT, INVALID_HANDLE_VALUE, SetHandleInformation, WAIT_TIMEOUT};
    use windows_sys::Win32::System::Threading::{
        CREATE_UNICODE_ENVIRONMENT, CreateProcessW, DeleteProcThreadAttributeList, EXTENDED_STARTUPINFO_PRESENT, InitializeProcThreadAttributeList,
        PROC_THREAD_ATTRIBUTE_HANDLE_LIST, PROCESS_INFORMATION, STARTF_USESTDHANDLES, STARTUPINFOEXW, TerminateProcess, UpdateProcThreadAttribute, WaitForSingleObject,
    };

    struct Process {
        handle: OwnedHandle,
        id: u32,
    }

    impl Running for Process {
        fn has_ended(&mut self) -> bool {
            // SAFETY: the handle is open for as long as this value lives.
            unsafe { WaitForSingleObject(self.handle.as_raw_handle() as HANDLE, 0) != WAIT_TIMEOUT }
        }

        fn ask_to_close(&mut self) {
            close_windows_of(self.id);
        }

        fn end(&mut self) {
            // SAFETY: as above.
            unsafe {
                TerminateProcess(self.handle.as_raw_handle() as HANDLE, 1);
                WaitForSingleObject(self.handle.as_raw_handle() as HANDLE, 5000);
            }
        }
    }

    /// Windows' own tool sends "close" to the windows of a program, like pressing the cross.
    pub fn close_windows_of(id: u32) {
        use std::os::windows::process::CommandExt;
        const NO_CONSOLE: u32 = 0x0800_0000;
        let _ = super::quiet(Command::new("taskkill.exe").args(["/PID", &id.to_string()])).creation_flags(NO_CONSOLE).status();
    }

    /// Writes one argument the way Windows programs read it back.
    fn quote(line: &mut Vec<u16>, arg: &OsStr) {
        let arg: Vec<u16> = arg.encode_wide().collect();
        line.push(u16::from(b'"'));
        let mut slashes = 0;
        for &c in &arg {
            if c == u16::from(b'\\') {
                slashes += 1;
            } else {
                if c == u16::from(b'"') {
                    line.extend(std::iter::repeat_n(u16::from(b'\\'), slashes + 1));
                }
                slashes = 0;
            }
            line.push(c);
        }
        line.extend(std::iter::repeat_n(u16::from(b'\\'), slashes));
        line.push(u16::from(b'"'));
    }

    /// The block in which a C program finds the files it was started with: how many, a flag for each, a handle for each.
    fn files_block(handles: [HANDLE; 5]) -> Vec<u8> {
        const OPEN: u8 = 0x01;
        const PIPE: u8 = 0x08;
        let mut block = (handles.len() as u32).to_ne_bytes().to_vec();
        block.extend(handles.map(|h| if h == INVALID_HANDLE_VALUE { 0 } else { OPEN | PIPE }));
        block.extend(handles.iter().flat_map(|h| (*h as usize).to_ne_bytes()));
        block
    }

    pub fn start_piped(program: &Path, args: &[OsString]) -> io::Result<Piped> {
        let (theirs_in, commands) = io::pipe()?;
        let (answers, theirs_out) = io::pipe()?;
        let (read, write) = (theirs_in.as_raw_handle() as HANDLE, theirs_out.as_raw_handle() as HANDLE);
        let mut line = vec![];
        quote(&mut line, program.as_os_str());
        for a in args {
            line.push(u16::from(b' '));
            quote(&mut line, a);
        }
        line.push(0);
        let program: Vec<u16> = program.as_os_str().encode_wide().chain([0]).collect();
        let mut block = files_block([INVALID_HANDLE_VALUE, INVALID_HANDLE_VALUE, INVALID_HANDLE_VALUE, read, write]);
        // Only these two are passed on, whatever else the app has open.
        let mut pass = [read, write];

        // SAFETY: every pointer given to Windows points into a value that lives until the calls are done, and the two
        // handles Windows gives back are taken over exactly once.
        unsafe {
            for h in pass {
                if SetHandleInformation(h, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT) == 0 {
                    return Err(io::Error::last_os_error());
                }
            }
            let mut size = 0;
            InitializeProcThreadAttributeList(std::ptr::null_mut(), 1, 0, &mut size);
            let mut room = vec![0usize; size.div_ceil(size_of::<usize>())];
            let list = room.as_mut_ptr().cast();
            if InitializeProcThreadAttributeList(list, 1, 0, &mut size) == 0 {
                return Err(io::Error::last_os_error());
            }
            let mut start: STARTUPINFOEXW = std::mem::zeroed();
            start.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
            start.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
            start.StartupInfo.hStdInput = INVALID_HANDLE_VALUE;
            start.StartupInfo.hStdOutput = INVALID_HANDLE_VALUE;
            start.StartupInfo.hStdError = INVALID_HANDLE_VALUE;
            start.StartupInfo.cbReserved2 = block.len() as u16;
            start.StartupInfo.lpReserved2 = block.as_mut_ptr();
            start.lpAttributeList = list;
            let mut made: PROCESS_INFORMATION = std::mem::zeroed();
            let ok = UpdateProcThreadAttribute(list, 0, PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize, pass.as_mut_ptr().cast(), size_of_val(&pass), std::ptr::null_mut(), std::ptr::null()) != 0
                && CreateProcessW(
                    program.as_ptr(),
                    line.as_mut_ptr(),
                    std::ptr::null(),
                    std::ptr::null(),
                    1,
                    EXTENDED_STARTUPINFO_PRESENT | CREATE_UNICODE_ENVIRONMENT,
                    std::ptr::null(),
                    std::ptr::null(),
                    &start.StartupInfo,
                    &mut made,
                ) != 0;
            let error = io::Error::last_os_error();
            DeleteProcThreadAttributeList(list);
            if !ok {
                return Err(error);
            }
            drop(OwnedHandle::from_raw_handle(made.hThread.cast()));
            let handle = OwnedHandle::from_raw_handle(made.hProcess.cast());
            Ok(Piped { commands, answers, running: Box::new(Process { handle, id: made.dwProcessId }) })
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn arguments_are_quoted_the_way_windows_reads_them() {
            let show = |a: &str| {
                let mut line = vec![];
                quote(&mut line, OsStr::new(a));
                String::from_utf16(&line).unwrap()
            };
            assert_eq!(show(r"C:\My Files\x"), r#""C:\My Files\x""#);
            assert_eq!(show(r"C:\My Files\"), r#""C:\My Files\\""#);
            assert_eq!(show(r#"a\"b"#), r#""a\\\"b""#);
        }
    }
}
