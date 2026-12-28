//! File types: Natendo Data Edit as a Windows handler for table files, for
//! the current user only (no administrator rights). The app is listed in
//! "Open with" and in Windows Settings > Default apps; it becomes a type's
//! default only when no other program claims that type at all. It never
//! overrides another app's choice and never touches the user's own
//! default-app choices: Windows asks the user to confirm those, so the app
//! opens the right Settings page instead.

use serde::Serialize;

/// Table types offered (default on in setup).
pub const TABLE_TYPES: &[&str] = &["csv", "tsv", "tab", "psv", "ssv"];
/// Plain text types offered (default off in setup).
pub const TEXT_TYPES: &[&str] = &["txt", "dat", "log", "prn"];
/// ProgId used for file-type associations.
pub const PROG_ID: &str = "NatendoDataEdit.Table";
pub const APP_NAME: &str = "Natendo Data Edit";
/// Registry subkey name under `HKCU\Software\Classes\*\shell`.
pub const VERB: &str = "NatendoDataEdit";
/// Label shown in the Explorer right-click menu.
pub const VERB_LABEL: &str = "Edit with Natendo Data Edit";
/// Allows Explorer to pass multiple selected files (up to 15 per launch).
pub const MULTI_SELECT: &str = "Document";
#[cfg(windows)]
const CAPS: &str = r"Software\Natendo\Data Edit\Capabilities";

/// One file type and whether this app handles it.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct TypeState {
    pub ext: String,
    /// Listed for this app ("Open with").
    pub on: bool,
    /// Plain text type (off unless chosen).
    pub text: bool,
}

/// Whether the Explorer right-click menu entry is supported and enabled.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
pub struct ContextMenuState {
    pub supported: bool,
    pub on: bool,
}

pub fn known(ext: &str) -> bool {
    TABLE_TYPES.contains(&ext) || TEXT_TYPES.contains(&ext)
}

/// The Windows Settings page where the user picks default apps for this app.
pub const SETTINGS_URI: &str = "ms-settings:defaultapps?registeredAppUser=Natendo%20Data%20Edit";

#[cfg(windows)]
mod imp {
    use super::*;
    use std::io;
    use winreg::enums::{HKEY_CLASSES_ROOT, HKEY_CURRENT_USER, KEY_READ, KEY_WRITE};
    use winreg::RegKey;

    fn classes_read() -> io::Result<RegKey> {
        RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(r"Software\Classes", KEY_READ)
    }

    fn classes_write() -> io::Result<RegKey> {
        RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey_with_flags(r"Software\Classes", KEY_READ | KEY_WRITE)
    }

    fn classes_create() -> io::Result<RegKey> {
        RegKey::predef(HKEY_CURRENT_USER)
            .create_subkey(r"Software\Classes")
            .map(|(k, _)| k)
    }

    fn exe() -> io::Result<String> {
        Ok(std::env::current_exe()?.to_string_lossy().to_string())
    }

    pub fn status() -> Vec<TypeState> {
        let hkcu = classes_read().ok();
        TABLE_TYPES
            .iter()
            .map(|e| (e, false))
            .chain(TEXT_TYPES.iter().map(|e| (e, true)))
            .map(|(e, text)| {
                let on = hkcu
                    .as_ref()
                    .and_then(|c| c.open_subkey(format!(r".{e}\OpenWithProgids")).ok())
                    .is_some_and(|k| k.enum_values().flatten().any(|(n, _)| n == PROG_ID));
                TypeState {
                    ext: (*e).to_string(),
                    on,
                    text,
                }
            })
            .collect()
    }

    fn register_app(c: &RegKey) -> io::Result<()> {
        let exe = exe()?;
        let (prog, _) = c.create_subkey(PROG_ID)?;
        prog.set_value("", &"Table (Natendo Data Edit)")?;
        prog.set_value("FriendlyTypeName", &"Table (Natendo Data Edit)")?;
        let (icon, _) = prog.create_subkey("DefaultIcon")?;
        icon.set_value("", &format!("\"{exe}\",0"))?;
        let (cmd, _) = prog.create_subkey(r"shell\open\command")?;
        cmd.set_value("", &format!("\"{exe}\" \"%1\""))?;
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let (caps, _) = hkcu.create_subkey(CAPS)?;
        caps.set_value("ApplicationName", &APP_NAME)?;
        caps.set_value(
            "ApplicationDescription",
            &"Edit tables in CSV, TSV and other delimited text files.",
        )?;
        let (apps, _) = hkcu.create_subkey(r"Software\RegisteredApplications")?;
        apps.set_value(APP_NAME, &CAPS)?;
        Ok(())
    }

    /// Does any program (this user's or the machine's) claim the type?
    fn claimed(ext: &str) -> bool {
        RegKey::predef(HKEY_CLASSES_ROOT)
            .open_subkey(format!(".{ext}"))
            .ok()
            .and_then(|k| k.get_value::<String, _>("").ok())
            .is_some_and(|v| !v.is_empty() && v != PROG_ID)
    }

    fn add(c: &RegKey, ext: &str) -> io::Result<()> {
        let (k, _) = c.create_subkey(format!(r".{ext}\OpenWithProgids"))?;
        k.set_raw_value(
            PROG_ID,
            &winreg::RegValue {
                bytes: Vec::new().into(),
                vtype: winreg::enums::RegType::REG_NONE,
            },
        )?;
        let caps = RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey_with_flags(format!(r"{CAPS}\FileAssociations"), KEY_READ | KEY_WRITE);
        let caps = match caps {
            Ok(k) => k,
            Err(_) => {
                RegKey::predef(HKEY_CURRENT_USER)
                    .create_subkey(format!(r"{CAPS}\FileAssociations"))?
                    .0
            }
        };
        caps.set_value(format!(".{ext}"), &PROG_ID)?;
        if !claimed(ext) {
            let (k, _) = c.create_subkey(format!(".{ext}"))?;
            k.set_value("", &PROG_ID)?;
        }
        Ok(())
    }

    pub(super) fn remove_at(c: &RegKey, hkcu: &RegKey, ext: &str) {
        if let Ok(k) = c.open_subkey_with_flags(format!(r".{ext}\OpenWithProgids"), KEY_WRITE) {
            let _ = k.delete_value(PROG_ID);
        }
        if let Ok(k) = c.open_subkey_with_flags(format!(".{ext}"), KEY_READ | KEY_WRITE) {
            if k.get_value::<String, _>("").is_ok_and(|v| v == PROG_ID) {
                let _ = k.delete_value("");
            }
        }
        if let Ok(k) = hkcu.open_subkey_with_flags(format!(r"{CAPS}\FileAssociations"), KEY_WRITE) {
            let _ = k.delete_value(format!(".{ext}"));
        }
        // Keys left empty are removed (never one that still holds anything).
        drop_if_empty(c, &format!(r".{ext}\OpenWithProgids"));
        drop_if_empty(c, &format!(".{ext}"));
    }

    /// Delete a key that has no values and no subkeys.
    fn drop_if_empty(parent: &RegKey, path: &str) {
        let empty = parent
            .open_subkey(path)
            .ok()
            .and_then(|k| k.query_info().ok())
            .is_some_and(|i| i.sub_keys == 0 && i.values == 0);
        if empty {
            let _ = parent.delete_subkey(path);
        }
    }

    /// Handle exactly these types (others offered are released).
    pub fn set(on: &[String]) -> io::Result<()> {
        if on.is_empty() {
            return remove_all();
        }
        let c = classes_create()?;
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        register_app(&c)?;
        for e in TABLE_TYPES.iter().chain(TEXT_TYPES) {
            if on.iter().any(|x| x == e) {
                add(&c, e)?;
            } else {
                remove_at(&c, &hkcu, e);
            }
        }
        Ok(())
    }

    fn remove_hkcu_app_at(hkcu: &RegKey) {
        if let Ok(k) = hkcu.open_subkey_with_flags(r"Software\RegisteredApplications", KEY_WRITE) {
            let _ = k.delete_value(APP_NAME);
        }
        let _ = hkcu.delete_subkey_all(r"Software\Natendo\Data Edit");
        drop_if_empty(hkcu, r"Software\Natendo");
    }

    /// Release every file type and remove the app's file-type registration.
    /// Does not touch the Explorer right-click menu (`*\shell\NatendoDataEdit`).
    pub(super) fn remove_all_at(c: &RegKey, hkcu: &RegKey) {
        for e in TABLE_TYPES.iter().chain(TEXT_TYPES) {
            remove_at(c, hkcu, e);
        }
        let _ = c.delete_subkey_all(PROG_ID);
        remove_hkcu_app_at(hkcu);
    }

    /// Release every type and remove the app's registration.
    pub fn remove_all() -> io::Result<()> {
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        match classes_write() {
            Ok(c) => remove_all_at(&c, &hkcu),
            Err(e) if e.kind() == io::ErrorKind::NotFound => remove_hkcu_app_at(&hkcu),
            Err(e) => return Err(e),
        }
        Ok(())
    }

    pub(super) fn context_menu_on_at(c: &RegKey) -> bool {
        c.open_subkey(format!(r"*\shell\{VERB}\command"))
            .ok()
            .and_then(|k| k.get_value::<String, _>("").ok())
            .is_some_and(|v| !v.trim().is_empty())
    }

    pub(super) fn set_context_menu_at(c: &RegKey, on: bool, exe: &str) -> io::Result<()> {
        if on {
            let (verb, _) = c.create_subkey(format!(r"*\shell\{VERB}"))?;
            verb.set_value("", &VERB_LABEL)?;
            verb.set_value("Icon", &format!("\"{exe}\",0"))?;
            verb.set_value("MultiSelectModel", &MULTI_SELECT)?;
            let (cmd, _) = verb.create_subkey("command")?;
            cmd.set_value("", &format!("\"{exe}\" \"%1\""))?;
            Ok(())
        } else {
            {
                let shell = match c.open_subkey_with_flags(r"*\shell", KEY_READ | KEY_WRITE) {
                    Ok(k) => k,
                    Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
                    Err(e) => return Err(e),
                };
                match shell.delete_subkey_all(VERB) {
                    Ok(()) => {}
                    Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
                    Err(e) => return Err(e),
                }
            }
            drop_if_empty(c, r"*\shell");
            drop_if_empty(c, "*");
            Ok(())
        }
    }

    pub(super) fn refresh_context_menu_at(c: &RegKey, exe: &str) -> io::Result<()> {
        if context_menu_on_at(c) {
            set_context_menu_at(c, true, exe)
        } else {
            Ok(())
        }
    }

    pub fn context_menu_status() -> ContextMenuState {
        let on = classes_read().ok().is_some_and(|c| context_menu_on_at(&c));
        ContextMenuState {
            supported: true,
            on,
        }
    }

    pub fn set_context_menu(on: bool) -> io::Result<()> {
        if on {
            let c = classes_create()?;
            let exe = exe()?;
            set_context_menu_at(&c, true, &exe)
        } else {
            let c = match classes_write() {
                Ok(k) => k,
                Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
                Err(e) => return Err(e),
            };
            set_context_menu_at(&c, false, "")
        }
    }

    pub fn refresh_context_menu() -> io::Result<()> {
        let c = match classes_read() {
            Ok(k) => k,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(e),
        };
        if !context_menu_on_at(&c) {
            return Ok(());
        }
        drop(c);
        let c = classes_write()?;
        let exe = exe()?;
        refresh_context_menu_at(&c, &exe)
    }

    pub fn open_settings() -> io::Result<()> {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        std::process::Command::new("explorer.exe")
            .arg(SETTINGS_URI)
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map(|_| ())
    }
}

#[cfg(not(windows))]
mod imp {
    use super::*;
    use std::io;

    fn unsupported() -> io::Error {
        io::Error::new(
            io::ErrorKind::Unsupported,
            "file types are set by the system on this platform",
        )
    }
    pub fn status() -> Vec<TypeState> {
        Vec::new()
    }
    pub fn set(_on: &[String]) -> io::Result<()> {
        Err(unsupported())
    }
    pub fn remove_all() -> io::Result<()> {
        Err(unsupported())
    }
    pub fn context_menu_status() -> ContextMenuState {
        ContextMenuState {
            supported: false,
            on: false,
        }
    }
    pub fn set_context_menu(_on: bool) -> io::Result<()> {
        Err(unsupported())
    }
    pub fn refresh_context_menu() -> io::Result<()> {
        Ok(())
    }
    pub fn open_settings() -> io::Result<()> {
        Err(unsupported())
    }
}

pub use imp::{
    context_menu_status, open_settings, refresh_context_menu, remove_all, set, set_context_menu,
    status,
};

/// `--register-file-types csv,tsv`, `--unregister-file-types`,
/// `--register-context-menu`, `--unregister-context-menu`, or
/// `--refresh-context-menu` (setup and uninstall): do it and return the exit
/// code, or `None` to start the app.
pub fn from_args(args: &[String]) -> Option<i32> {
    match args {
        [flag, list] if flag == "--register-file-types" => {
            let mut on: Vec<String> = status()
                .into_iter()
                .filter(|t| t.on)
                .map(|t| t.ext)
                .collect();
            for e in list
                .split(',')
                .map(|e| e.trim().trim_start_matches('.').to_ascii_lowercase())
            {
                if known(&e) && !on.contains(&e) {
                    on.push(e);
                }
            }
            Some(i32::from(set(&on).is_err()))
        }
        [flag] if flag == "--unregister-file-types" => Some(i32::from(remove_all().is_err())),
        [flag] if flag == "--register-context-menu" => {
            Some(i32::from(set_context_menu(true).is_err()))
        }
        [flag] if flag == "--unregister-context-menu" => {
            Some(i32::from(set_context_menu(false).is_err()))
        }
        [flag] if flag == "--refresh-context-menu" => {
            Some(i32::from(refresh_context_menu().is_err()))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_known_types_are_offered() {
        assert!(known("csv") && known("txt"));
        assert!(!known("exe") && !known("") && !known("csv\\..\\x"));
        assert_eq!(from_args(&["--version".into()]), None);
        assert_eq!(from_args(&[]), None);
    }

    #[test]
    fn context_menu_args_reject_extra_or_unknown_flags() {
        assert_eq!(
            from_args(&["--register-context-menu".into(), "extra".into()]),
            None
        );
        assert_eq!(
            from_args(&["--unregister-context-menu".into(), "extra".into()]),
            None
        );
        assert_eq!(
            from_args(&["--refresh-context-menu".into(), "extra".into()]),
            None
        );
        assert_eq!(from_args(&["--unknown-context-menu".into()]), None);
    }

    #[cfg(not(windows))]
    #[test]
    fn context_menu_stubs_on_non_windows() {
        assert_eq!(
            context_menu_status(),
            ContextMenuState {
                supported: false,
                on: false
            }
        );
        assert_eq!(
            set_context_menu(true).unwrap_err().kind(),
            std::io::ErrorKind::Unsupported
        );
        assert_eq!(
            set_context_menu(false).unwrap_err().kind(),
            std::io::ErrorKind::Unsupported
        );
        assert!(refresh_context_menu().is_ok());
        assert_eq!(from_args(&["--refresh-context-menu".into()]), Some(0));
    }

    #[cfg(windows)]
    mod win_tests {
        use super::super::imp::*;
        use super::super::*;
        use std::sync::atomic::{AtomicU64, Ordering};
        use std::time::{SystemTime, UNIX_EPOCH};
        use winreg::enums::HKEY_CURRENT_USER;
        use winreg::RegKey;

        static SEQ: AtomicU64 = AtomicU64::new(0);

        struct TempHive {
            path: String,
            hkcu: RegKey,
            classes: RegKey,
        }

        impl TempHive {
            fn new() -> Self {
                let nanos = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap()
                    .as_nanos();
                let seq = SEQ.fetch_add(1, Ordering::Relaxed);
                let path = format!(
                    r"Software\NatendoDataEditTest-{}-{nanos}-{seq}",
                    std::process::id()
                );
                let (hkcu, _) = RegKey::predef(HKEY_CURRENT_USER)
                    .create_subkey(&path)
                    .expect("create temp test hive");
                let (classes, _) = hkcu
                    .create_subkey("Classes")
                    .expect("create temp Classes key");
                Self {
                    path,
                    hkcu,
                    classes,
                }
            }
        }

        impl Drop for TempHive {
            fn drop(&mut self) {
                let _ = RegKey::predef(HKEY_CURRENT_USER).delete_subkey_all(&self.path);
            }
        }

        #[test]
        fn enable_writes_expected_values_with_spaces_in_exe() {
            let h = TempHive::new();
            let exe = r"C:\Program Files\Natendo Data Edit\Natendo Data Edit.exe";
            assert!(!context_menu_on_at(&h.classes));

            set_context_menu_at(&h.classes, true, exe).unwrap();

            assert!(context_menu_on_at(&h.classes));
            let verb = h
                .classes
                .open_subkey(format!(r"*\shell\{VERB}"))
                .expect("verb key");
            assert_eq!(verb.get_value::<String, _>("").unwrap(), VERB_LABEL);
            assert_eq!(
                verb.get_value::<String, _>("Icon").unwrap(),
                format!("\"{exe}\",0")
            );
            assert_eq!(
                verb.get_value::<String, _>("MultiSelectModel").unwrap(),
                MULTI_SELECT
            );
            let cmd = verb.open_subkey("command").expect("command key");
            assert_eq!(
                cmd.get_value::<String, _>("").unwrap(),
                format!("\"{exe}\" \"%1\"")
            );
        }

        #[test]
        fn blank_command_counts_as_off() {
            let h = TempHive::new();
            let (cmd, _) = h
                .classes
                .create_subkey(format!(r"*\shell\{VERB}\command"))
                .unwrap();
            cmd.set_value("", &"").unwrap();
            assert!(!context_menu_on_at(&h.classes));
            cmd.set_value("", &"   \t ").unwrap();
            assert!(!context_menu_on_at(&h.classes));
            cmd.set_value("", &r#""C:\app.exe" "%1""#).unwrap();
            assert!(context_menu_on_at(&h.classes));
        }

        #[test]
        fn disable_removes_verb_and_empty_parents_and_is_idempotent() {
            let h = TempHive::new();
            assert!(set_context_menu_at(&h.classes, false, "").is_ok());

            set_context_menu_at(&h.classes, true, r"C:\Natendo\app.exe").unwrap();
            assert!(context_menu_on_at(&h.classes));

            set_context_menu_at(&h.classes, false, "").unwrap();
            assert!(!context_menu_on_at(&h.classes));
            assert!(h.classes.open_subkey(format!(r"*\shell\{VERB}")).is_err());
            assert!(h.classes.open_subkey(r"*\shell").is_err());
            assert!(h.classes.open_subkey("*").is_err());

            assert!(set_context_menu_at(&h.classes, false, "").is_ok());
        }

        #[test]
        fn disable_when_verb_absent_leaves_empty_parents_intact() {
            let h = TempHive::new();
            h.classes.create_subkey(r"*\shell").unwrap();

            set_context_menu_at(&h.classes, false, "").unwrap();

            assert!(h.classes.open_subkey(r"*\shell").is_ok());
            assert!(h.classes.open_subkey("*").is_ok());
        }

        #[test]
        fn disable_preserves_sibling_verbs_and_parents() {
            let h = TempHive::new();
            let (other, _) = h
                .classes
                .create_subkey(r"*\shell\OtherApp\command")
                .unwrap();
            other.set_value("", &r#""C:\other.exe" "%1""#).unwrap();

            set_context_menu_at(&h.classes, true, r"C:\Natendo\app.exe").unwrap();
            set_context_menu_at(&h.classes, false, "").unwrap();

            assert!(h.classes.open_subkey(format!(r"*\shell\{VERB}")).is_err());
            assert!(h.classes.open_subkey(r"*\shell\OtherApp\command").is_ok());
            assert!(h.classes.open_subkey(r"*\shell").is_ok());
            assert!(h.classes.open_subkey("*").is_ok());
        }

        #[test]
        fn remove_all_leaves_context_menu_untouched() {
            let h = TempHive::new();
            set_context_menu_at(&h.classes, true, r"C:\Natendo\app.exe").unwrap();

            let (prog, _) = h.classes.create_subkey(PROG_ID).unwrap();
            prog.set_value("", &"Table").unwrap();
            let (owp, _) = h.classes.create_subkey(r".csv\OpenWithProgids").unwrap();
            owp.set_value(PROG_ID, &"").unwrap();
            let (caps, _) = h
                .hkcu
                .create_subkey(format!(r"{CAPS}\FileAssociations"))
                .unwrap();
            caps.set_value(".csv", &PROG_ID).unwrap();
            let (apps, _) = h
                .hkcu
                .create_subkey(r"Software\RegisteredApplications")
                .unwrap();
            apps.set_value(APP_NAME, &CAPS).unwrap();

            remove_all_at(&h.classes, &h.hkcu);

            assert!(h.classes.open_subkey(PROG_ID).is_err());
            assert!(h.classes.open_subkey(".csv").is_err());
            assert!(h
                .hkcu
                .open_subkey(r"Software\RegisteredApplications")
                .unwrap()
                .get_value::<String, _>(APP_NAME)
                .is_err());
            assert!(h.hkcu.open_subkey(r"Software\Natendo\Data Edit").is_err());
            assert!(context_menu_on_at(&h.classes));
        }

        #[test]
        fn refresh_updates_exe_only_when_on() {
            let h = TempHive::new();
            refresh_context_menu_at(&h.classes, r"C:\New\app.exe").unwrap();
            assert!(!context_menu_on_at(&h.classes));

            set_context_menu_at(&h.classes, true, r"C:\Old\app.exe").unwrap();
            refresh_context_menu_at(&h.classes, r"C:\New Dir\app.exe").unwrap();
            assert!(context_menu_on_at(&h.classes));

            let verb = h.classes.open_subkey(format!(r"*\shell\{VERB}")).unwrap();
            assert_eq!(
                verb.get_value::<String, _>("Icon").unwrap(),
                r#""C:\New Dir\app.exe",0"#
            );
            let cmd = verb.open_subkey("command").unwrap();
            assert_eq!(
                cmd.get_value::<String, _>("").unwrap(),
                r#""C:\New Dir\app.exe" "%1""#
            );
        }
    }
}
