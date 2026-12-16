//! Undo history kept after closing (the "undo journal").
//!
//! For a tab with no unsaved changes, the engine's undo and redo steps refer
//! to the file's bytes on disk (a save moves them onto the saved file), so
//! they can be written out and read back in a later run. This keeps them:
//!
//! - in the app's own folder (`%LOCALAPPDATA%\...\journal`), never beside the
//!   data or a session file;
//! - sealed with ChaCha20-Poly1305 under a random key that Windows protects
//!   for this user only (DPAPI); a fresh random 96-bit nonce per write;
//! - as a small sealed header (the file's path, name, size, date and a
//!   sampled fingerprint) apart from the sealed history, so the Recovery
//!   window lists journals and private checks run without opening up to
//!   512 MB; the history's associated data binds the header's facts, so a
//!   journal moved onto another file's name does not open;
//! - bounded: 512 MB each, 1 GB in all (oldest go first), 30 days.
//!
//! A journal is used only when its file is reopened through a saved session
//! or the start-up reopen and the file still matches (size, time and
//! fingerprint); otherwise it is deleted. Private, encrypted and marked tabs
//! never get one, and marking a file or folder private deletes theirs.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{ChaCha20Poly1305, Key, Nonce};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::docs::{CmdError, CmdResult};

const MAGIC: &[u8; 4] = b"NDJ1";
const EXT: &str = "ndj";
/// Largest journal (sealed), and largest history once unpacked.
pub const MAX_JOURNAL: u64 = 512 << 20;
/// All journals together.
pub const MAX_TOTAL: u64 = 1 << 30;
/// Kept this long after it was written.
pub const MAX_AGE_MS: u64 = 30 * 86_400_000;
/// The page's own part (look steps, checkpoint names, recipe log).
pub const MAX_PAGE_BYTES: usize = 8 << 20;
const MAX_HEADER: u32 = 64 << 10;
const KEY_FILE: &str = "key.bin";
const NOTES_FILE: &str = "notes.json";
/// Mixed into DPAPI so another program's DPAPI blob is not ours.
const ENTROPY: &[u8] = b"Natendo Data Edit undo journal key v1";

/// What the header says (sealed on its own).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Header {
    pub v: u32,
    pub path: String,
    pub size: u64,
    pub modified: u64,
    /// Sampled fingerprint of the file's bytes (hex SHA-256).
    pub print: String,
    /// When written (ms since 1970).
    pub saved: u64,
}

/// One kept journal, as the Recovery window lists it.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Kept {
    pub id: String,
    pub name: String,
    pub folder: String,
    pub bytes: u64,
    pub saved: u64,
}

/// A file as seen when its history image was made: (size, time) and the
/// sampled fingerprint.
#[derive(Debug, Clone, PartialEq)]
pub struct Seen {
    pub stamp: (u64, u64),
    pub print: String,
}

impl Seen {
    pub fn now(path: &Path) -> CmdResult<Seen> {
        let stamp = crate::sessfile::stamp_of(path)
            .ok_or_else(|| CmdError::new("invalid", "that file is not there"))?;
        let print =
            fingerprint(path).map_err(|_| CmdError::new("error", "could not read the file"))?;
        Ok(Seen { stamp, print })
    }
}

/// What came back for a file.
#[derive(Debug)]
pub struct Back {
    pub engine: Vec<u8>,
    pub page: serde_json::Value,
}

/// The app's one store (set up by [`init`]; purges reach it from anywhere).
static STORE: std::sync::LazyLock<Journals> = std::sync::LazyLock::new(Journals::default);

/// The app's store.
pub fn global() -> &'static Journals {
    &STORE
}

/// Where the app keeps its journals (`%LOCALAPPDATA%\...\journal`).
pub fn init(app_local: PathBuf) {
    STORE.init(app_local);
}

/// Delete the journals of a file or of everything under a folder, on a
/// background thread (it unwraps the key and reads headers).
pub fn purge_soon(path: PathBuf) {
    let _ = std::thread::Builder::new()
        .name("journal-purge".into())
        .spawn(move || global().purge_under(&path));
}

#[derive(Default)]
pub struct Journals {
    dir: Mutex<Option<PathBuf>>,
    key: Mutex<Option<[u8; 32]>>,
    /// Said once at the next chance (a key that could not be opened, a quit
    /// that ran out of time).
    notes: Mutex<Vec<String>>,
}

fn now_ms() -> u64 {
    crate::extras::now_ms()
}

/// Sampled fingerprint: the first and last 64 KB and 16 evenly spaced 4 KB
/// blocks, with the size (about 1 ms; read only when a journal is written or
/// used).
pub fn fingerprint(path: &Path) -> std::io::Result<String> {
    use std::io::{Seek, SeekFrom};
    let mut f = std::fs::File::open(path)?;
    let len = f.metadata()?.len();
    let mut h = Sha256::new();
    h.update(len.to_le_bytes());
    let mut take = |f: &mut std::fs::File, at: u64, n: u64| -> std::io::Result<()> {
        let n = n.min(len.saturating_sub(at));
        if n == 0 {
            return Ok(());
        }
        f.seek(SeekFrom::Start(at))?;
        let mut buf = vec![0u8; n as usize];
        f.read_exact(&mut buf)?;
        h.update(at.to_le_bytes());
        h.update(&buf);
        Ok(())
    };
    take(&mut f, 0, 64 << 10)?;
    for k in 1..=16u64 {
        take(&mut f, len / 17 * k, 4 << 10)?;
    }
    take(&mut f, len.saturating_sub(64 << 10), 64 << 10)?;
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

fn random<const N: usize>() -> CmdResult<[u8; N]> {
    let mut b = [0u8; N];
    getrandom::fill(&mut b).map_err(|_| CmdError::new("error", "no random numbers"))?;
    Ok(b)
}

#[cfg(windows)]
fn dpapi(data: &[u8], protect: bool) -> Option<Vec<u8>> {
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{
        CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };
    let input = CRYPT_INTEGER_BLOB {
        cbData: data.len() as u32,
        pbData: data.as_ptr() as *mut u8,
    };
    let entropy = CRYPT_INTEGER_BLOB {
        cbData: ENTROPY.len() as u32,
        pbData: ENTROPY.as_ptr() as *mut u8,
    };
    let mut out = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: std::ptr::null_mut(),
    };
    // SAFETY: the blobs point at live buffers for the call; the output is
    // copied out and then freed with LocalFree, as DPAPI requires.
    unsafe {
        let ok = if protect {
            CryptProtectData(
                &input,
                std::ptr::null(),
                &entropy,
                std::ptr::null(),
                std::ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        } else {
            CryptUnprotectData(
                &input,
                std::ptr::null_mut(),
                &entropy,
                std::ptr::null(),
                std::ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        };
        if ok == 0 || out.pbData.is_null() {
            return None;
        }
        let v = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        LocalFree(out.pbData as _);
        Some(v)
    }
}

#[cfg(all(not(windows), not(test)))]
fn dpapi(_data: &[u8], _protect: bool) -> Option<Vec<u8>> {
    None
}

/// Tests off Windows: no DPAPI, so the key is kept as it is (the sealing,
/// checks, caps and purges are still tested everywhere).
#[cfg(all(not(windows), test))]
fn dpapi(data: &[u8], _protect: bool) -> Option<Vec<u8>> {
    Some(data.to_vec())
}

/// Write `bytes` to `path` through a temporary file that is synced first,
/// so a killed write leaves the old file or none, never half of one.
fn write_synced(path: &Path, bytes: &[u8]) -> CmdResult<()> {
    crate::extras::write_atomic(path, bytes)
}

impl Journals {
    pub fn init(&self, dir: PathBuf) {
        *self.dir.lock().unwrap_or_else(|p| p.into_inner()) = Some(dir.join("journal"));
    }

    fn dir(&self) -> CmdResult<PathBuf> {
        self.dir
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
            .ok_or_else(|| CmdError::new("error", "no journal folder"))
    }

    /// Lines to say once: this run's, and those the last run left (quitting
    /// ran out of time).
    pub fn take_notes(&self) -> Vec<String> {
        let mut out = std::mem::take(&mut *self.notes.lock().unwrap_or_else(|p| p.into_inner()));
        if let Ok(dir) = self.dir() {
            let file = dir.join(NOTES_FILE);
            if let Ok(b) = crate::extras::read_capped(&file, 16 << 10, "notes") {
                let left: Vec<String> = serde_json::from_slice(&b).unwrap_or_default();
                for n in left.into_iter().take(8) {
                    if !out.contains(&n) {
                        out.push(n);
                    }
                }
            }
            let _ = std::fs::remove_file(file);
        }
        out
    }

    /// Leave this run's lines for the next start (called at quit).
    pub fn save_notes(&self) {
        let n = self.notes.lock().unwrap_or_else(|p| p.into_inner()).clone();
        if n.is_empty() {
            return;
        }
        if let (Ok(dir), Ok(b)) = (self.dir(), serde_json::to_vec(&n)) {
            let _ = std::fs::create_dir_all(&dir);
            let _ = crate::extras::write_atomic(&dir.join(NOTES_FILE), &b);
        }
    }

    fn note(&self, s: &str) {
        let mut n = self.notes.lock().unwrap_or_else(|p| p.into_inner());
        if !n.iter().any(|x| x == s) {
            n.push(s.to_string());
        }
    }

    /// The key: made once (a second start racing us keeps the first one
    /// written), wrapped by DPAPI. If it cannot be unwrapped (a profile
    /// restored elsewhere, a password reset), the old journals cannot be
    /// read: they are deleted and a new key is made.
    fn key(&self) -> CmdResult<[u8; 32]> {
        let mut slot = self.key.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(k) = *slot {
            return Ok(k);
        }
        let dir = self.dir()?;
        std::fs::create_dir_all(&dir)
            .map_err(|_| CmdError::new("error", "could not make the journal folder"))?;
        let file = dir.join(KEY_FILE);
        for _ in 0..3 {
            if let Ok(blob) = crate::extras::read_capped(&file, 4096, "the key") {
                if let Some(k) = dpapi(&blob, false).filter(|k| k.len() == 32) {
                    let mut out = [0u8; 32];
                    out.copy_from_slice(&k);
                    *slot = Some(out);
                    return Ok(out);
                }
                // Not ours to read any more: start again.
                self.delete_all_files(&dir);
                let _ = std::fs::remove_file(&file);
                self.note("Undo history kept from before could not be opened on this Windows account, so it was deleted.");
            }
            let k: [u8; 32] = random()?;
            let blob = dpapi(&k, true).ok_or_else(|| {
                CmdError::new("error", "Windows could not protect the undo history key")
            })?;
            // Created once: never over a key another start wrote meanwhile.
            let tmp = dir.join(format!("key.{}.tmp", std::process::id()));
            {
                let mut f = std::fs::File::create(&tmp)
                    .map_err(|_| CmdError::new("error", "could not write the key"))?;
                f.write_all(&blob)
                    .and_then(|_| f.sync_all())
                    .map_err(|_| CmdError::new("error", "could not write the key"))?;
            }
            let made = std::fs::hard_link(&tmp, &file).is_ok();
            let _ = std::fs::remove_file(&tmp);
            if made {
                *slot = Some(k);
                return Ok(k);
            }
            // Someone else made it first: read theirs.
        }
        Err(CmdError::new(
            "error",
            "could not set up the undo history key",
        ))
    }

    fn name_for(&self, key: &[u8; 32], path: &Path) -> String {
        let mut h = Sha256::new();
        h.update(key);
        h.update(b"name");
        h.update(crate::extras::same_key(path).as_bytes());
        let d = h.finalize();
        d[..16]
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>()
            + "."
            + EXT
    }

    fn cipher(key: &[u8; 32]) -> ChaCha20Poly1305 {
        ChaCha20Poly1305::new(Key::from_slice(key))
    }

    fn payload_aad(h: &Header) -> Vec<u8> {
        let mut a = b"NDJ1 history".to_vec();
        a.extend(Sha256::digest(
            crate::extras::same_key(Path::new(&h.path)).as_bytes(),
        ));
        a.extend(h.size.to_le_bytes());
        a.extend(h.modified.to_le_bytes());
        a.extend(h.print.as_bytes());
        a
    }

    /// Keep `engine` (the engine's history image) and `page` (the page's
    /// part) for the file at `path` as it is now (tests; the app goes
    /// through [`Journals::write_seen`]).
    #[cfg(test)]
    pub fn write(&self, path: &Path, engine: &[u8], page: &serde_json::Value) -> CmdResult<()> {
        let seen = Seen::now(path)?;
        self.write_seen(path, &seen, engine, page)
    }

    /// [`Journals::write`] for the file as it was `seen` when the history
    /// image was made (under the tab's lock). Sealed only if the file still
    /// has that size and time just before the write lands: a file changed
    /// meanwhile (by another program, or saved again from a new tab) never
    /// gets an older history under its new stamp.
    pub fn write_seen(
        &self,
        path: &Path,
        seen: &Seen,
        engine: &[u8],
        page: &serde_json::Value,
    ) -> CmdResult<()> {
        let page_bytes =
            serde_json::to_vec(page).map_err(|e| CmdError::new("error", e.to_string()))?;
        if page_bytes.len() > MAX_PAGE_BYTES {
            return Err(CmdError::new("too_large", "too much to keep"));
        }
        let key = self.key()?;
        let (size, modified) = seen.stamp;
        let print = seen.print.clone();
        let header = Header {
            v: 1,
            path: path.to_string_lossy().into_owned(),
            size,
            modified,
            print,
            saved: now_ms(),
        };
        // The history: lengths, then deflated.
        let mut plain = Vec::with_capacity(engine.len() + page_bytes.len() + 16);
        plain.extend((engine.len() as u64).to_le_bytes());
        plain.extend(engine);
        plain.extend(&page_bytes);
        let mut z = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::fast());
        z.write_all(&plain)
            .map_err(|_| CmdError::new("error", "could not pack the history"))?;
        drop(plain);
        let packed = z
            .finish()
            .map_err(|_| CmdError::new("error", "could not pack the history"))?;
        let c = Self::cipher(&key);
        let hn: [u8; 12] = random()?;
        let pn: [u8; 12] = random()?;
        let hbytes =
            serde_json::to_vec(&header).map_err(|e| CmdError::new("error", e.to_string()))?;
        let hct = c
            .encrypt(
                Nonce::from_slice(&hn),
                Payload {
                    msg: &hbytes,
                    aad: b"NDJ1 header",
                },
            )
            .map_err(|_| CmdError::new("error", "could not seal"))?;
        let aad = Self::payload_aad(&header);
        let pct = c
            .encrypt(
                Nonce::from_slice(&pn),
                Payload {
                    msg: &packed,
                    aad: &aad,
                },
            )
            .map_err(|_| CmdError::new("error", "could not seal"))?;
        let total = 4 + 4 + 12 + hct.len() + 12 + pct.len();
        if total as u64 > MAX_JOURNAL {
            return Err(CmdError::new(
                "too_large",
                "the undo history is too large to keep",
            ));
        }
        let mut out = Vec::with_capacity(total);
        out.extend(MAGIC);
        out.extend((hct.len() as u32).to_le_bytes());
        out.extend(hn);
        out.extend(&hct);
        out.extend(pn);
        out.extend(&pct);
        let dir = self.dir()?;
        if Seen::now(path).ok().as_ref() != Some(seen) {
            return Err(CmdError::new(
                "journal",
                "the file changed while its undo history was kept",
            ));
        }
        write_synced(&dir.join(self.name_for(&key, path)), &out)?;
        self.trim(&dir);
        Ok(())
    }

    fn open_header(c: &ChaCha20Poly1305, file: &Path) -> Option<(Header, u64)> {
        let mut f = std::fs::File::open(file).ok()?;
        let mut head = [0u8; 8];
        f.read_exact(&mut head).ok()?;
        if &head[..4] != MAGIC {
            return None;
        }
        let n = u32::from_le_bytes(head[4..8].try_into().ok()?);
        if n > MAX_HEADER {
            return None;
        }
        let mut buf = vec![0u8; 12 + n as usize];
        f.read_exact(&mut buf).ok()?;
        let plain = c
            .decrypt(
                Nonce::from_slice(&buf[..12]),
                Payload {
                    msg: &buf[12..],
                    aad: b"NDJ1 header",
                },
            )
            .ok()?;
        let h: Header = serde_json::from_slice(&plain).ok()?;
        (h.v == 1).then_some((h, 8 + 12 + n as u64))
    }

    /// The history kept for `path`, if any and if the file still matches.
    /// A journal that does not open or no longer matches is deleted
    /// (`Err` says so in one line).
    pub fn read(&self, path: &Path) -> CmdResult<Option<Back>> {
        let dir = self.dir()?;
        let key = self.key()?;
        let file = dir.join(self.name_for(&key, path));
        if !file.is_file() {
            return Ok(None);
        }
        let gone = |why: &str| {
            let _ = std::fs::remove_file(&file);
            Err(CmdError::new("journal", why.to_string()))
        };
        let c = Self::cipher(&key);
        let Some((h, at)) = Self::open_header(&c, &file) else {
            return gone("its undo history could not be read, so it was deleted");
        };
        if crate::extras::same_key(Path::new(&h.path)) != crate::extras::same_key(path) {
            return gone("its undo history could not be read, so it was deleted");
        }
        if now_ms().saturating_sub(h.saved) > MAX_AGE_MS {
            return gone("its undo history was older than 30 days, so it was deleted");
        }
        let same = crate::sessfile::stamp_of(path) == Some((h.size, h.modified))
            && fingerprint(path).is_ok_and(|p| p == h.print);
        if !same {
            return gone("the file changed since, so its undo history could not come back");
        }
        let bytes = match crate::extras::read_capped(&file, MAX_JOURNAL, "undo history") {
            Ok(b) => b,
            Err(_) => return gone("its undo history could not be read, so it was deleted"),
        };
        let rest = &bytes[at as usize..];
        if rest.len() < 12 {
            return gone("its undo history could not be read, so it was deleted");
        }
        let Ok(packed) = c.decrypt(
            Nonce::from_slice(&rest[..12]),
            Payload {
                msg: &rest[12..],
                aad: &Self::payload_aad(&h),
            },
        ) else {
            return gone("its undo history could not be read, so it was deleted");
        };
        drop(bytes);
        let mut plain = Vec::new();
        let r = flate2::read::DeflateDecoder::new(&packed[..])
            .take(MAX_JOURNAL + 1)
            .read_to_end(&mut plain);
        if r.is_err() || plain.len() as u64 > MAX_JOURNAL || plain.len() < 8 {
            return gone("its undo history could not be read, so it was deleted");
        }
        let n = u64::from_le_bytes(plain[..8].try_into().unwrap_or_default()) as usize;
        if n > plain.len() - 8 || plain.len() - 8 - n > MAX_PAGE_BYTES {
            return gone("its undo history could not be read, so it was deleted");
        }
        let page: serde_json::Value = match serde_json::from_slice(&plain[8 + n..]) {
            Ok(v) => v,
            Err(_) => return gone("its undo history could not be read, so it was deleted"),
        };
        let engine = plain[8..8 + n].to_vec();
        Ok(Some(Back { engine, page }))
    }

    /// Delete the journal of one file (Clear undo history; used up).
    pub fn remove(&self, path: &Path) {
        if let (Ok(dir), Ok(key)) = (self.dir(), self.key()) {
            let _ = std::fs::remove_file(dir.join(self.name_for(&key, path)));
        }
    }

    /// Every journal with its header (headers only are opened).
    fn each(&self) -> Vec<(PathBuf, Option<Header>, u64, std::time::SystemTime)> {
        let (Ok(dir), Ok(key)) = (self.dir(), self.key()) else {
            return Vec::new();
        };
        let c = Self::cipher(&key);
        std::fs::read_dir(&dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.path().extension().is_some_and(|x| x == EXT))
            .map(|e| {
                let p = e.path();
                let m = e.metadata().ok();
                let h = Self::open_header(&c, &p).map(|(h, _)| h);
                (
                    p,
                    h,
                    m.as_ref().map_or(0, |m| m.len()),
                    m.and_then(|m| m.modified().ok())
                        .unwrap_or(std::time::UNIX_EPOCH),
                )
            })
            .collect()
    }

    /// Delete the journals of a file, or of every file under a folder (put
    /// in private file mode, marked secret, saved encrypted).
    pub fn purge_under(&self, path: &Path) {
        let key = crate::extras::same_key(path);
        for (p, h, _, _) in self.each() {
            let hit = h.is_none_or(|h| {
                let k = crate::extras::same_key(Path::new(&h.path));
                k == key
                    || k.strip_prefix(key.as_str()).is_some_and(|r| {
                        r.starts_with(std::path::is_separator)
                            || key.ends_with(std::path::is_separator)
                    })
            });
            if hit {
                let _ = std::fs::remove_file(p);
            }
        }
    }

    fn delete_all_files(&self, dir: &Path) {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            if e.path().extension().is_some_and(|x| x == EXT) {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }

    /// Delete every journal (the setting turned off, Delete all).
    pub fn clear_all(&self) {
        if let Ok(dir) = self.dir() {
            self.delete_all_files(&dir);
        }
    }

    /// The kept journals, newest first; `private` hides files in private
    /// file mode now (checked here, at show time).
    pub fn list(&self, private: &dyn Fn(&Path) -> bool) -> Vec<Kept> {
        let mut out: Vec<(u64, Kept)> = self
            .each()
            .into_iter()
            .filter_map(|(p, h, bytes, _)| {
                let h = h?;
                let path = PathBuf::from(&h.path);
                if private(&path) {
                    return None;
                }
                let id = p.file_stem()?.to_string_lossy().into_owned();
                let folder = crate::extras::folder_labels(std::slice::from_ref(&path))
                    .pop()
                    .unwrap_or_default();
                Some((
                    h.saved,
                    Kept {
                        id,
                        name: crate::extras::name_of(&path),
                        folder,
                        bytes,
                        saved: h.saved,
                    },
                ))
            })
            .collect();
        out.sort_by_key(|k| std::cmp::Reverse(k.0));
        out.into_iter().map(|(_, k)| k).collect()
    }

    /// Delete one journal by its id (from [`Journals::list`]).
    pub fn delete(&self, id: &str) -> CmdResult<()> {
        if id.len() != 32 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(CmdError::new("bad_request", "not a kept undo history"));
        }
        let dir = self.dir()?;
        let _ = std::fs::remove_file(dir.join(format!("{id}.{EXT}")));
        Ok(())
    }

    /// Delete journals past 30 days, unreadable ones, and the oldest past
    /// 1 GB in all. Runs on a background thread after the window shows.
    pub fn prune(&self) {
        let Ok(dir) = self.dir() else { return };
        // A write cut off by the app closing leaves its temporary file:
        // never read, removed here.
        let tmp = natendo_engine::save::TEMP_PREFIX;
        for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let old = e
                .metadata()
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.elapsed().ok())
                .is_some_and(|age| age.as_secs() > 600);
            if old && e.file_name().to_string_lossy().starts_with(tmp) {
                let _ = std::fs::remove_file(e.path());
            }
        }
        self.trim(&dir);
    }

    fn trim(&self, _dir: &Path) {
        let now = now_ms();
        let mut all = self.each();
        all.retain(|(p, h, _, _)| match h {
            Some(h) if now.saturating_sub(h.saved) <= MAX_AGE_MS => true,
            _ => {
                let _ = std::fs::remove_file(p);
                false
            }
        });
        all.sort_by(|a, b| {
            let s = |x: &Option<Header>| x.as_ref().map_or(0, |h| h.saved);
            s(&b.1).cmp(&s(&a.1))
        });
        let mut total = 0u64;
        for (p, _, bytes, _) in all {
            total += bytes;
            if total > MAX_TOTAL {
                let _ = std::fs::remove_file(p);
            }
        }
    }

    /// Say at the next start that quitting ran out of time for some.
    pub fn note_skipped(&self, n: usize) {
        if n > 0 {
            self.note(
                "Some undo history was not kept when the app last closed (it took too long).",
            );
        }
    }
}

#[cfg(test)]
#[path = "journal_tests.rs"]
mod tests;
