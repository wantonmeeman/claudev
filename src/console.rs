//! Your terminal: raw keys, its size, and finding programs.
use std::path::PathBuf;

pub fn on_path(name: &str) -> Option<PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH")?).map(|dir| dir.join(name)).find(|path| path.is_file())
}

/// The folder this program really lives in, even when started through a shortcut link.
pub fn program_dir() -> Option<PathBuf> {
    let program = std::env::current_exe().ok()?;
    let real = if cfg!(unix) { program.canonicalize().ok()? } else { program };
    Some(real.parent()?.to_path_buf())
}

pub fn size() -> (u16, u16) {
    terminal_size::terminal_size().map_or((120, 30), |(w, h)| (w.0, h.0))
}

#[cfg(windows)]
mod system {
    use windows_sys::Win32::System::Console::*;

    /// Puts your terminal back as it was.
    pub struct Raw(Vec<(STD_HANDLE, u32)>);

    impl Drop for Raw {
        fn drop(&mut self) {
            for &(which, mode) in &self.0 {
                // SAFETY: a standard handle and a mode it had before
                unsafe { SetConsoleMode(GetStdHandle(which), mode) };
            }
        }
    }

    /// Stop your terminal handling keys and output itself.
    pub fn raw() -> std::io::Result<Raw> {
        let mut saved = Vec::new();
        for (which, change) in [
            (STD_INPUT_HANDLE, (|_| 0x0200 | 0x0080) as fn(u32) -> u32), // raw VT input, no quick edit
            (STD_OUTPUT_HANDLE, |mode| mode | 0x0001 | 0x0004 | 0x0008),
        ] {
            let mut mode = 0;
            // SAFETY: a standard handle and a local to write to
            unsafe {
                if GetConsoleMode(GetStdHandle(which), &mut mode) != 0 {
                    SetConsoleMode(GetStdHandle(which), change(mode));
                    saved.push((which, mode));
                }
            } // otherwise not a console (testing)
        }
        Ok(Raw(saved))
    }

    /// Let ANSI colour codes work.
    pub fn colours() {
        let mut mode = 0;
        // SAFETY: a standard handle and a local to write to
        unsafe {
            if GetConsoleMode(GetStdHandle(STD_OUTPUT_HANDLE), &mut mode) != 0 {
                SetConsoleMode(GetStdHandle(STD_OUTPUT_HANDLE), mode | 0x0001 | 0x0004);
            }
        }
    }

    /// Pass raw terminal input (VT sequences, Ctrl+C as \x03) to `take` until it says stop.
    pub fn read_keys(mut take: impl FnMut(&str) -> bool) {
        let mut buffer = [0u16; 4096];
        let mut high = None; // half of a surrogate pair
        loop {
            let mut count = 0;
            // SAFETY: the buffer is as long as said
            let ok = unsafe {
                ReadConsoleW(GetStdHandle(STD_INPUT_HANDLE), buffer.as_mut_ptr().cast(), 4096, &mut count,
                             std::ptr::null())
            };
            if ok == 0 {
                return;
            }
            let mut units: Vec<u16> = high.take().into_iter().chain(buffer[..count as usize].iter().copied()).collect();
            if units.last().is_some_and(|u| (0xd800..0xdc00).contains(u)) {
                high = units.pop();
            }
            if !take(&String::from_utf16_lossy(&units)) {
                return;
            }
        }
    }
}

#[cfg(unix)]
mod system {
    use std::io::Read;

    pub struct Raw(Option<libc::termios>);

    impl Drop for Raw {
        fn drop(&mut self) {
            if let Some(old) = self.0 {
                // SAFETY: settings this terminal had before
                unsafe { libc::tcsetattr(0, libc::TCSADRAIN, &old) };
            }
        }
    }

    pub fn raw() -> std::io::Result<Raw> {
        // SAFETY: termios is plain data, filled by tcgetattr before use
        unsafe {
            let mut old: libc::termios = std::mem::zeroed();
            if libc::tcgetattr(0, &mut old) != 0 {
                return Ok(Raw(None)); // not a terminal (testing)
            }
            let mut new = old;
            libc::cfmakeraw(&mut new);
            if libc::tcsetattr(0, libc::TCSAFLUSH, &new) != 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(Raw(Some(old)))
        }
    }

    pub fn read_keys(mut take: impl FnMut(&str) -> bool) {
        let (mut buffer, mut held) = ([0u8; 4096], Vec::new());
        let mut input = std::io::stdin().lock();
        while let Ok(read @ 1..) = input.read(&mut buffer) {
            if !take(&crate::host::decode(&mut held, &buffer[..read])) {
                return;
            }
        }
    }
}

pub use system::{Raw, raw, read_keys};
#[cfg(windows)]
pub use system::colours;
