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
/// When `private` is true, also marks the clipboard on Windows so clipboard history and cloud sync skip it.
pub fn set_text(text: &str, owner: isize, private: bool) -> Result<(), String> {
    // The clipboard ends text at a NUL: the rest would be lost without a word.
    if text.contains('\0') {
        return Err(
            "a cell holds a NUL character, which the clipboard cannot carry: save the rows to a file instead"
                .into(),
        );
    }
    #[cfg(windows)]
    {
        win::set(text, owner, private)
    }
    #[cfg(not(windows))]
    {
        let _ = (owner, private);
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
        fn RegisterClipboardFormatW(name: *const u16) -> u32;
        #[cfg(test)]
        fn IsClipboardFormatAvailable(format: u32) -> i32;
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

    pub(super) const EXCLUDE_MONITOR: &str = "ExcludeClipboardContentFromMonitorProcessing";
    pub(super) const CAN_HISTORY: &str = "CanIncludeInClipboardHistory";
    pub(super) const CAN_CLOUD: &str = "CanUploadToCloudClipboard";

    pub(super) fn register(name: &str) -> Result<u32, String> {
        let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
        // SAFETY: `wide` is NUL-terminated UTF-16 valid for the call.
        let fmt = unsafe { RegisterClipboardFormatW(wide.as_ptr()) };
        if fmt == 0 {
            Err("the clipboard privacy format could not be registered".into())
        } else {
            Ok(fmt)
        }
    }

    unsafe fn alloc_dword(val: u32) -> Result<*mut c_void, String> {
        let full = || "the clipboard could not take the text: not enough memory".to_string();
        let mem = GlobalAlloc(GMEM_MOVEABLE, 4);
        if mem.is_null() {
            return Err(full());
        }
        let p = GlobalLock(mem).cast::<u8>();
        if p.is_null() {
            GlobalFree(mem);
            return Err(full());
        }
        std::slice::from_raw_parts_mut(p, 4).copy_from_slice(&val.to_le_bytes());
        GlobalUnlock(mem);
        Ok(mem)
    }

    pub fn set(text: &str, owner: isize, private: bool) -> Result<(), String> {
        let units = text.encode_utf16().count();
        let full = || "the clipboard could not take the text: not enough memory".to_string();
        // SAFETY: each allocated block is written only within its size while locked, and freed on every
        // error path before SetClipboardData takes ownership of it.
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

            // Register and allocate the privacy formats before opening or emptying the clipboard, so a failure
            // leaves the clipboard untouched.
            let mut extras: Vec<(u32, *mut c_void)> = Vec::new();
            if private {
                let specs = [
                    (EXCLUDE_MONITOR, 1u32),
                    (CAN_HISTORY, 0u32),
                    (CAN_CLOUD, 0u32),
                ];
                for (name, val) in specs {
                    let fmt = match register(name) {
                        Ok(f) => f,
                        Err(e) => {
                            GlobalFree(mem);
                            for (_, b) in extras {
                                GlobalFree(b);
                            }
                            return Err(e);
                        }
                    };
                    match alloc_dword(val) {
                        Ok(b) => extras.push((fmt, b)),
                        Err(e) => {
                            GlobalFree(mem);
                            for (_, b) in extras {
                                GlobalFree(b);
                            }
                            return Err(e);
                        }
                    }
                }
            }

            let open = match Open::new(owner) {
                Ok(o) => o,
                Err(e) => {
                    GlobalFree(mem);
                    for (_, b) in extras {
                        GlobalFree(b);
                    }
                    return Err(e);
                }
            };
            if EmptyClipboard() == 0 || SetClipboardData(CF_UNICODETEXT, mem).is_null() {
                GlobalFree(mem);
                for (_, b) in extras {
                    GlobalFree(b);
                }
                return Err("the clipboard could not be written".into());
            }
            for (i, &(fmt, block)) in extras.iter().enumerate() {
                if SetClipboardData(fmt, block).is_null() {
                    // Fail closed: never leave unmarked private text on the clipboard.
                    EmptyClipboard();
                    for &(_, b) in &extras[i..] {
                        GlobalFree(b);
                    }
                    return Err("the clipboard could not be written".into());
                }
            }
            drop(open);
        }
        Ok(())
    }

    #[cfg(test)]
    pub(super) fn read_format_dword(name: &str) -> Result<Option<u32>, String> {
        let fmt = register(name)?;
        let _open = Open::new(0)?;
        unsafe {
            if IsClipboardFormatAvailable(fmt) == 0 {
                return Ok(None);
            }
            let mem = GetClipboardData(fmt);
            if mem.is_null() {
                return Ok(None);
            }
            let p = GlobalLock(mem).cast::<u8>();
            if p.is_null() {
                return Err("could not lock clipboard format".into());
            }
            let size = GlobalSize(mem);
            let val = if size >= 4 {
                let bytes = std::slice::from_raw_parts(p, 4);
                Some(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
            } else {
                None
            };
            GlobalUnlock(mem);
            Ok(val)
        }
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
        assert!(super::set_text("a\0b", 0, false)
            .unwrap_err()
            .contains("NUL"));
        assert!(super::set_text("a\0b", 0, true)
            .unwrap_err()
            .contains("NUL"));
        assert_eq!(super::until_nul(&[97, 0, 98]), &[97]);
        assert_eq!(super::until_nul(&[97, 98]), &[97, 98]);
    }

    #[cfg(windows)]
    #[test]
    fn private_sets_windows_exclusion_formats() {
        if super::sequence().is_none() {
            return;
        }
        super::set_text("natendo-private-test", 0, true).unwrap();
        let got = super::with_text(String::from_utf16_lossy).unwrap();
        assert_eq!(got, "natendo-private-test");
        assert_eq!(
            super::win::read_format_dword(super::win::CAN_HISTORY).unwrap(),
            Some(0)
        );
        assert_eq!(
            super::win::read_format_dword(super::win::CAN_CLOUD).unwrap(),
            Some(0)
        );
        assert!(super::win::read_format_dword(super::win::EXCLUDE_MONITOR)
            .unwrap()
            .is_some());

        // Plain write does not carry the privacy exclusion formats.
        super::set_text("natendo-plain-test", 0, false).unwrap();
        let got = super::with_text(String::from_utf16_lossy).unwrap();
        assert_eq!(got, "natendo-plain-test");
        assert_eq!(
            super::win::read_format_dword(super::win::CAN_HISTORY).unwrap(),
            None
        );
        assert_eq!(
            super::win::read_format_dword(super::win::CAN_CLOUD).unwrap(),
            None
        );
        assert_eq!(
            super::win::read_format_dword(super::win::EXCLUDE_MONITOR).unwrap(),
            None
        );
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
