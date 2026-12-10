//! Whether the clipboard changed since this app last wrote to it: Windows counts every change (any program's) in
//! one number. The window could only find out by reading the clipboard, which WebView2 asks the user about first.

/// The clipboard's change count (None where there is none to ask).
pub fn sequence() -> Option<u32> {
    #[cfg(windows)]
    {
        #[link(name = "user32")]
        extern "system" {
            fn GetClipboardSequenceNumber() -> u32;
        }
        // SAFETY: takes nothing and only returns a number; it never fails (0 means no access to the
        // clipboard's window station, which is told apart below).
        #[allow(unsafe_code)]
        let n = unsafe { GetClipboardSequenceNumber() };
        if n == 0 {
            None
        } else {
            Some(n)
        }
    }
    #[cfg(not(windows))]
    {
        None
    }
}

// Large copies and pastes go to and from the clipboard here, so the text never passes through the window.

/// Put `text` on the clipboard exactly as it is (CF_UNICODETEXT). Takes about twice its size on top of it.
pub fn set_text(text: &str, owner: isize) -> Result<(), String> {
    // The clipboard ends text at a NUL: the rest would be lost without a word.
    if text.contains('\0') {
        return Err(
            "a cell holds a NUL character, which the clipboard cannot carry: save the rows to a file instead"
                .into(),
        );
    }
    #[cfg(windows)]
    {
        win::set(text, owner)
    }
    #[cfg(not(windows))]
    {
        let _ = owner;
        Err("there is no clipboard here".into())
    }
}

/// Run `f` on the clipboard's text as UTF-16 units, up to its ending NUL.
pub fn with_text<T>(f: impl FnOnce(&[u16]) -> T) -> Result<T, String> {
    #[cfg(windows)]
    {
        win::with(|all| f(until_nul(all)))
    }
    #[cfg(not(windows))]
    {
        let _ = (f, until_nul);
        Err("there is no clipboard here".into())
    }
}

fn until_nul(units: &[u16]) -> &[u16] {
    units
        .iter()
        .position(|&u| u == 0)
        .map_or(units, |n| &units[..n])
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod win {
    use std::ffi::c_void;

    const CF_UNICODETEXT: u32 = 13;
    const GMEM_MOVEABLE: u32 = 2;

    #[link(name = "user32")]
    extern "system" {
        fn OpenClipboard(owner: *mut c_void) -> i32;
        fn CloseClipboard() -> i32;
        fn EmptyClipboard() -> i32;
        fn SetClipboardData(format: u32, data: *mut c_void) -> *mut c_void;
        fn GetClipboardData(format: u32) -> *mut c_void;
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GlobalAlloc(flags: u32, bytes: usize) -> *mut c_void;
        fn GlobalFree(mem: *mut c_void) -> *mut c_void;
        fn GlobalLock(mem: *mut c_void) -> *mut c_void;
        fn GlobalUnlock(mem: *mut c_void) -> i32;
        fn GlobalSize(mem: *mut c_void) -> usize;
    }

    /// The clipboard, open; closed when dropped.
    struct Open;

    impl Open {
        /// `owner`: a window of ours when writing (Windows may refuse a write with no owner), else 0.
        fn new(owner: isize) -> Result<Open, String> {
            // Another program may hold it for a moment.
            for _ in 0..20 {
                // SAFETY: the owner is null or a window handle; a success is matched by CloseClipboard in drop.
                if unsafe { OpenClipboard(owner as *mut c_void) } != 0 {
                    return Ok(Open);
                }
                std::thread::sleep(std::time::Duration::from_millis(25));
            }
            Err("another program is using the clipboard: try again".into())
        }
    }

    impl Drop for Open {
        fn drop(&mut self) {
            // SAFETY: this thread opened it.
            unsafe { CloseClipboard() };
        }
    }

    pub fn set(text: &str, owner: isize) -> Result<(), String> {
        let units = text.encode_utf16().count();
        let full = || "the clipboard could not take the text: not enough memory".to_string();
        // SAFETY: the block holds `units + 1` UTF-16 units and is written only inside that, while locked.
        // The clipboard owns it once SetClipboardData succeeds; until then it is freed here.
        unsafe {
            let mem = GlobalAlloc(GMEM_MOVEABLE, (units + 1) * 2);
            if mem.is_null() {
                return Err(full());
            }
            let p = GlobalLock(mem).cast::<u16>();
            if p.is_null() {
                GlobalFree(mem);
                return Err(full());
            }
            let out = std::slice::from_raw_parts_mut(p, units + 1);
            for (slot, u) in out.iter_mut().zip(text.encode_utf16().chain([0])) {
                *slot = u;
            }
            GlobalUnlock(mem);
            let open = match Open::new(owner) {
                Ok(o) => o,
                Err(e) => {
                    GlobalFree(mem);
                    return Err(e);
                }
            };
            if EmptyClipboard() == 0 || SetClipboardData(CF_UNICODETEXT, mem).is_null() {
                GlobalFree(mem);
                return Err("the clipboard could not be written".into());
            }
            drop(open);
        }
        Ok(())
    }

    pub fn with<T>(f: impl FnOnce(&[u16]) -> T) -> Result<T, String> {
        let _open = Open::new(0)?;
        // SAFETY: the handle stays the clipboard's and is only read, locked, while the clipboard is open;
        // GlobalSize bounds the slice.
        unsafe {
            let mem = GetClipboardData(CF_UNICODETEXT);
            if mem.is_null() {
                return Err("the clipboard holds no text".into());
            }
            let p = GlobalLock(mem).cast::<u16>();
            if p.is_null() {
                return Err("the clipboard could not be read".into());
            }
            let out = f(std::slice::from_raw_parts(p, GlobalSize(mem) / 2));
            GlobalUnlock(mem);
            Ok(out)
        }
    }
}

#[cfg(test)]
mod tests {
    /// Never touches the real clipboard: only what happens before and after it.
    #[test]
    fn nul_is_refused_and_ends_what_is_read() {
        assert!(super::set_text("a\0b", 0).unwrap_err().contains("NUL"));
        assert_eq!(super::until_nul(&[97, 0, 98]), &[97]);
        assert_eq!(super::until_nul(&[97, 98]), &[97, 98]);
    }

    #[test]
    fn the_count_is_there_and_steady_while_nothing_writes() {
        let a = super::sequence();
        let b = super::sequence();
        if cfg!(windows) {
            // A session with no clipboard (a service, such as a build runner) has no count: None, never a guess.
            if a.is_none() {
                assert_eq!(b, None);
                return;
            }
            // Another program may write in between; two reads in a row almost never differ.
            assert!(b >= a);
        } else {
            assert_eq!(a, None);
        }
    }
}
