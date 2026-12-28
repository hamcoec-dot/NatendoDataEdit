//! Fixed-width text: columns sit at character positions, padded with
//! spaces. Column starts are guessed from the positions where every line
//! has a space, and can be set by hand. Tabs count as moving to the next
//! multiple of 8.

use std::borrow::Cow;
use std::collections::HashMap;
use std::io::Write;
use std::path::Path;
use std::sync::Arc;

use crate::encoding::Encoding;
use crate::table::Sink;
use crate::{detect, encoding, Document, Error, Progress};

/// Lines looked at when guessing.
pub const GUESS_LINES: usize = 2_000;
/// Widest line position considered when guessing, in characters.
pub const GUESS_WIDTH: usize = 10_000;
/// Lines shown on the ruler.
pub const RULER_LINES: usize = 40;
/// Characters of each ruler line.
pub const RULER_CHARS: usize = 400;

/// The line with tabs turned into spaces.
pub fn expand_tabs(line: &str) -> Cow<'_, str> {
    if !line.contains('\t') {
        return Cow::Borrowed(line);
    }
    let mut out = String::with_capacity(line.len() + 16);
    let mut n = 0usize;
    for c in line.chars() {
        if c == '\t' {
            let to = (n / 8 + 1) * 8;
            out.extend(std::iter::repeat_n(' ', to - n));
            n = to;
        } else {
            out.push(c);
            n += 1;
        }
    }
    Cow::Owned(out)
}

/// Lines of the text without their line breaks (`\n`, `\r\n` or `\r`).
pub fn lines(text: &str) -> impl Iterator<Item = &str> {
    text.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l))
}

#[derive(Clone, Copy, Default)]
struct ColStat {
    spaces: u32,
    digits: u32,
    letters: u32,
    other: u32,
    space_to_nonspace: u32,
    digit_counts: [u32; 10],
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CharClass {
    Space,
    PureDigit,
    PureLetter,
    Mixed,
}

impl ColStat {
    fn class(self, total: u32) -> CharClass {
        let nonspace = total.saturating_sub(self.spaces);
        if nonspace == 0 || nonspace * 10 < total * 9 {
            return CharClass::Space;
        }
        if self.digits * 20 >= nonspace * 19 {
            CharClass::PureDigit
        } else if self.letters * 20 >= nonspace * 19 {
            CharClass::PureLetter
        } else {
            CharClass::Mixed
        }
    }

    /// Digit value when >= 98% of digits at this position are the same single digit
    /// (e.g. leading zeros or a fixed prefix).
    fn constant_digit(self) -> Option<u8> {
        if self.digits == 0 {
            return None;
        }
        let (d, &max_d) = self
            .digit_counts
            .iter()
            .enumerate()
            .max_by_key(|&(_, &c)| c)?;
        if max_d * 50 >= self.digits * 49 {
            Some(d as u8)
        } else {
            None
        }
    }

    /// True when >= 98% of digits at this position are the same single digit.
    fn is_constant_digit(self) -> bool {
        self.constant_digit().is_some()
    }
}

fn is_valid_ymd(y: u32, m: u32, d: u32) -> bool {
    if !(1900..=2100).contains(&y) || !(1..=12).contains(&m) || d == 0 {
        return false;
    }
    let max_d = match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if (y % 4 == 0 && y % 100 != 0) || y % 400 == 0 {
                29
            } else {
                28
            }
        }
        _ => return false,
    };
    d <= max_d
}

fn parse_4(chars: &[char]) -> Option<u32> {
    let mut v = 0u32;
    for &c in chars {
        v = v * 10 + c.to_digit(10)?;
    }
    Some(v)
}

fn parse_2(chars: &[char]) -> Option<u32> {
    Some(chars[0].to_digit(10)? * 10 + chars[1].to_digit(10)?)
}

fn looks_like_date8(rows: &[Vec<char>], start: usize) -> bool {
    let mut checked = 0usize;
    let mut ymd = 0usize;
    let mut mdy = 0usize;
    for r in rows {
        if r.len() < start + 8 {
            continue;
        }
        let s = &r[start..start + 8];
        if !s.iter().all(|c| c.is_ascii_digit()) {
            continue;
        }
        checked += 1;
        if let (Some(y), Some(m), Some(d)) =
            (parse_4(&s[0..4]), parse_2(&s[4..6]), parse_2(&s[6..8]))
        {
            if is_valid_ymd(y, m, d) {
                ymd += 1;
            }
        }
        if let (Some(m), Some(d), Some(y)) =
            (parse_2(&s[0..2]), parse_2(&s[2..4]), parse_4(&s[4..8]))
        {
            if is_valid_ymd(y, m, d) {
                mdy += 1;
            }
        }
    }
    checked >= 5 && (ymd * 20 >= checked * 19 || mdy * 20 >= checked * 19)
}

/// Guess where columns start using three signals:
/// 1. Exact space columns (positions that are spaces in every line).
/// 2. Near-universal space columns (>= 95% spaces with clear left-aligned starts, when >= 10 lines).
/// 3. Packed-segment boundaries: strict digit <-> letter transitions, embedded 8-digit dates
///    (`YYYYMMDD` / `MMDDYYYY`), and constant-digit resets (including constant non-zero prefixes
///    of 2+ digits before zero-padded numeric runs) inside longer digit runs (when >= 5 lines).
///
/// The first column always starts at 0.
pub fn guess_starts<'a>(sample: impl Iterator<Item = &'a str>) -> Vec<u32> {
    let rows: Vec<Vec<char>> = sample
        .filter(|l| !l.trim().is_empty())
        .take(GUESS_LINES)
        .map(|l| expand_tabs(l).chars().take(GUESS_WIDTH).collect())
        .collect();
    if rows.is_empty() {
        return vec![0];
    }
    let n = rows.len() as u32;
    let width = rows.iter().map(Vec::len).max().unwrap_or(0);
    if width == 0 {
        return vec![0];
    }

    let mut stats = vec![ColStat::default(); width];
    for r in &rows {
        let mut prev_space = false;
        for (i, st) in stats.iter_mut().enumerate() {
            let c = r.get(i).copied().unwrap_or(' ');
            if c == ' ' {
                st.spaces += 1;
                prev_space = true;
            } else {
                if let Some(d) = c.to_digit(10) {
                    st.digits += 1;
                    st.digit_counts[d as usize] += 1;
                } else if c.is_ascii_alphabetic() {
                    st.letters += 1;
                } else {
                    st.other += 1;
                }
                if i > 0 && prev_space {
                    st.space_to_nonspace += 1;
                }
                prev_space = false;
            }
        }
    }

    let mut split = vec![false; width];
    split[0] = true;

    // Tier 1: exact space columns (every line has a space at i - 1, at least one non-space at i).
    for i in 1..width {
        if stats[i - 1].spaces == n && stats[i].spaces < n {
            split[i] = true;
        }
    }

    // Tier 2: near-universal space columns (>= 95% spaces at i - 1, >= 80% non-space left-aligned
    // starts at i; never splits inside a right-aligned numeric column where both sides are digits).
    if n >= 10 {
        for i in 1..width {
            if split[i] {
                continue;
            }
            let prev_nonspace = n - stats[i - 1].spaces;
            let nonspace = n - stats[i].spaces;
            let both_digits = prev_nonspace > 0
                && stats[i - 1].digits == prev_nonspace
                && nonspace > 0
                && stats[i].digits == nonspace;
            if !both_digits
                && stats[i - 1].spaces * 20 >= n * 19
                && nonspace * 5 >= n * 4
                && stats[i].space_to_nonspace * 2 >= nonspace
            {
                split[i] = true;
            }
        }
    }

    // Tier 3: packed-segment boundaries (strict digit <-> letter transitions & embedded 8-digit dates).
    if n >= 5 {
        let classes: Vec<CharClass> = stats.iter().map(|s| s.class(n)).collect();
        for i in 1..width {
            if matches!(
                (classes[i - 1], classes[i]),
                (CharClass::PureDigit, CharClass::PureLetter)
                    | (CharClass::PureLetter, CharClass::PureDigit)
            ) {
                split[i] = true;
            }
        }

        // Scan contiguous PureDigit runs for embedded 8-digit dates and packed numeric field resets.
        let mut date_mask = vec![false; width];
        let mut run = 0usize;
        while run < width {
            if classes[run] != CharClass::PureDigit {
                run += 1;
                continue;
            }
            let start = run;
            while run < width
                && classes[run] == CharClass::PureDigit
                && (run == start || !split[run])
            {
                run += 1;
            }
            let end = run;
            if end - start >= 10 {
                let mut pos = start;
                while pos + 8 <= end {
                    if looks_like_date8(&rows, pos) {
                        if pos > start {
                            split[pos] = true;
                        }
                        if pos + 8 < end {
                            split[pos + 8] = true;
                        }
                        for m in &mut date_mask[pos..pos + 8] {
                            *m = true;
                        }
                        pos += 8;
                    } else {
                        pos += 1;
                    }
                }
            }
            // Tier 3c: inside a PureDigit run (outside detected 8-digit dates), a varying digit
            // followed immediately by >= 2 constant digits marks the start of a new zero-padded or
            // fixed-prefix numeric field.
            // Tier 3d: a constant non-zero prefix (2+ constant digits ending in a non-zero digit)
            // followed immediately by >= 2 constant zeros marks the start of a zero-padded numeric
            // run. Guarding `!date_mask[i - 2] && !date_mask[i - 1] && !split[i - 1]` prevents
            // false splits right after an embedded date or an existing split, and `take_while`
            // stops the varying-digit check at the next already-split boundary (such as a date)
            // so a constant segment before a date doesn't split prematurely.
            if n >= 20 && end - start >= 6 {
                for i in (start + 1)..(end - 2) {
                    if split[i] || date_mask[i] || date_mask[i + 1] {
                        continue;
                    }
                    let tier_3c = !stats[i - 1].is_constant_digit()
                        && stats[i].is_constant_digit()
                        && stats[i + 1].is_constant_digit();
                    let tier_3d = i >= start + 2
                        && !date_mask[i - 2]
                        && !date_mask[i - 1]
                        && !split[i - 1]
                        && stats[i - 2].constant_digit().is_some()
                        && matches!(stats[i - 1].constant_digit(), Some(d) if d != 0)
                        && stats[i].constant_digit() == Some(0)
                        && stats[i + 1].constant_digit() == Some(0);
                    if tier_3c || tier_3d {
                        let has_varying_after = (i + 2..end)
                            .take_while(|&j| !split[j])
                            .any(|j| !date_mask[j] && !stats[j].is_constant_digit());
                        if has_varying_after {
                            split[i] = true;
                        }
                    }
                }
            }
        }
    }

    let mut starts: Vec<u32> = split
        .iter()
        .enumerate()
        .filter_map(|(i, &on)| on.then_some(i as u32))
        .collect();
    starts.truncate(crate::import::MAX_IMPORT_COLS);
    starts
}

/// Check column starts: increasing, the first one 0 (added when missing).
pub fn normalize(starts: &[u32]) -> Result<Vec<u32>, Error> {
    let mut s: Vec<u32> = starts.to_vec();
    s.sort_unstable();
    s.dedup();
    if s.first() != Some(&0) {
        s.insert(0, 0);
    }
    if s.len() > crate::import::MAX_IMPORT_COLS {
        return Err(Error::Invalid(format!(
            "at most {} columns",
            crate::import::MAX_IMPORT_COLS
        )));
    }
    Ok(s)
}

/// Whether `data` looks like a fixed-width text file (no consistent non-space
/// delimiter, plus either uniform record lengths or aligned multi-space column gaps).
/// Bounded to the first [`detect::HEAD_BYTES`] bytes.
pub fn looks_fixed_width(data: &[u8], ext: Option<&str>) -> bool {
    if data.is_empty() {
        return false;
    }
    let truncated = data.len() >= detect::HEAD_BYTES;
    let head = &data[..data.len().min(detect::HEAD_BYTES)];
    let enc = encoding::detect(head);
    let body = &head[enc.bom_len.min(head.len())..];
    let (decoded, _) = encoding::decode_all(body, enc.encoding);
    if decoded.is_empty() || decoded.contains('\0') {
        return false;
    }
    // Drop a potentially mid-line truncated final line when the file is larger than HEAD_BYTES.
    let sample_str = if truncated && !decoded.ends_with('\n') {
        match decoded.rfind('\n') {
            Some(pos) => &decoded[..pos],
            None => return false,
        }
    } else {
        decoded.as_str()
    };

    // Never hijack files that already have a confident non-space delimiter or a `sep=` line.
    let det = detect::detect(sample_str.as_bytes(), detect::Hints { ext, quote: None });
    if det.sep_line {
        return false;
    }
    let best = det.best();
    if best.columns >= 2
        && det.is_confident()
        && !best.dialect.delimiter().iter().all(|&b| b == b' ')
    {
        return false;
    }

    // Collect up to 200 non-empty lines, expanding tabs once.
    const SAMPLE_LINES: usize = 200;
    let expanded: Vec<String> = lines(sample_str)
        .filter(|l| !l.trim().is_empty())
        .take(SAMPLE_LINES)
        .map(|l| expand_tabs(l).into_owned())
        .collect();
    if expanded.len() < 3 {
        return false;
    }

    // Signal A: uniform record length (packed or space-padded fixed-width records).
    let lengths: Vec<usize> = expanded.iter().map(|l| l.chars().count()).collect();
    let uniform = |lens: &[usize]| -> bool {
        if lens.len() < 3 {
            return false;
        }
        let mut counts: HashMap<usize, usize> = HashMap::new();
        for &len in lens {
            *counts.entry(len).or_insert(0) += 1;
        }
        let Some((&mode_len, &mode_count)) = counts.iter().max_by_key(|&(_, &c)| c) else {
            return false;
        };
        mode_len >= 20 && mode_count * 10 >= lens.len() * 9
    };
    if uniform(&lengths) || (lengths.len() >= 4 && uniform(&lengths[1..])) {
        return true;
    }

    // Signal B: aligned space-padded columns (e.g. trailing spaces trimmed so lengths vary).
    let starts = guess_starts(expanded.iter().map(String::as_str));
    if starts.len() < 2 {
        return false;
    }
    let char_lines: Vec<Vec<char>> = expanded.iter().map(|l| l.chars().collect()).collect();
    let half = char_lines.len().div_ceil(2);
    for &s in starts.iter().skip(1) {
        let s = s as usize;
        let mut has_left = 0usize;
        let mut wide_gap = 0usize;
        for chars in &char_lines {
            let prefix = &chars[..s.min(chars.len())];
            if prefix.iter().any(|&c| c != ' ') {
                has_left += 1;
            }
            if s >= 2 && s <= chars.len() && chars[s - 1] == ' ' && chars[s - 2] == ' ' {
                wide_gap += 1;
            }
        }
        if has_left >= half && wide_gap >= half {
            return true;
        }
    }
    false
}

/// Cut one line at the column starts.
pub fn split_line(line: &str, starts: &[u32], keep_spaces: bool, out: &mut Vec<String>) {
    let mut offs = Vec::new();
    let mut bytes = Vec::new();
    split_line_with(line, starts, keep_spaces, &mut offs, &mut bytes, out);
}

fn split_line_with(
    line: &str,
    starts: &[u32],
    keep_spaces: bool,
    offs: &mut Vec<usize>,
    bytes: &mut Vec<usize>,
    out: &mut Vec<String>,
) {
    out.clear();
    offs.clear();
    bytes.clear();
    let line = expand_tabs(line);
    // Byte offset of each start (or the end of the line).
    offs.extend(line.char_indices().map(|(i, _)| i));
    let at = |c: u32| offs.get(c as usize).copied().unwrap_or(line.len());
    bytes.extend(starts.iter().map(|&s| at(s)));
    bytes.push(line.len());
    for w in bytes.windows(2) {
        let (a, b) = (w[0].min(line.len()), w[1].min(line.len()));
        let cell = &line[a..b.max(a)];
        out.push(if keep_spaces {
            cell.to_string()
        } else {
            cell.trim().to_string()
        });
    }
}

/// Read fixed-width text into `sink` (trailing blank lines dropped by it).
pub(crate) fn read(
    text: &str,
    starts: &[u32],
    keep_spaces: bool,
    progress: &Progress,
    sink: &mut Sink,
) -> Result<(), Error> {
    let starts = if starts.is_empty() {
        guess_starts(lines(text))
    } else {
        normalize(starts)?
    };
    progress.start(text.len().max(1) as u64);
    let mut row = Vec::new();
    let mut offs = Vec::new();
    let mut bytes = Vec::new();
    let mut since_report = 0u64;
    let mut rows_since = 0u32;
    for line in lines(text) {
        if sink.full() {
            break;
        }
        since_report += line.len() as u64 + 1;
        rows_since += 1;
        if rows_since >= 4096 {
            progress.step(since_report)?;
            since_report = 0;
            rows_since = 0;
        }
        if line.is_empty() {
            sink.empty_rows(1);
            continue;
        }
        split_line_with(line, &starts, keep_spaces, &mut offs, &mut bytes, &mut row);
        sink.row(&row)?;
    }
    if since_report > 0 {
        progress.step(since_report)?;
    }
    Ok(())
}

/// The first lines for the ruler (tabs expanded, cut to 400 characters).
pub fn ruler_lines(text: &str) -> Vec<String> {
    lines(text)
        .take(RULER_LINES)
        .map(|l| expand_tabs(l).chars().take(RULER_CHARS).collect())
        .collect()
}

// ---- Exact-format round-trip save ---------------------------------------------------------------

/// How an edited cell shorter than its fixed column width is padded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PadStyle {
    /// Left-aligned, padded on the right with spaces (default).
    RightSpace,
    /// Right-aligned, padded on the left with spaces.
    LeftSpace,
    /// Zero-padded numeric, padded on the left with `'0'` when the edited value is all ASCII digits.
    LeftZero,
}

/// Exact layout of an imported fixed-width file so Ctrl+S can save back in place.
#[derive(Debug, Clone)]
pub struct FixedShape {
    pub starts: Vec<u32>,
    pub widths: Vec<u32>,
    pub last_padded: bool,
    pub col_pad: Vec<PadStyle>,
    pub keep_spaces: bool,
    pub encoding: Encoding,
    pub bom: bool,
    pub crlf: bool,
    pub trailing_newline: bool,
    raw_bytes: Arc<Vec<u8>>,
    /// `(byte_offset, byte_len)` inside `raw_bytes` for each base row (empty for stateful encodings).
    line_spans: Vec<(u32, u32)>,
    /// Raw byte spans of trailing blank/whitespace-only lines dropped by `Sink::finish()`.
    trailing_blank_spans: Vec<(u32, u32)>,
}

fn is_stateful(enc: Encoding) -> bool {
    matches!(enc, Encoding::Utf7)
        || matches!(enc, Encoding::Legacy(e) if e == encoding_rs::ISO_2022_JP)
}

/// Scan raw line spans matching `fixed::lines` (`\n` and `\r\n` only, never lone `\r`),
/// returning `(spans, crlf, trailing_newline)`.
fn scan_raw_spans(data: &[u8], bom_len: usize, enc: Encoding) -> (Vec<(u32, u32)>, bool, bool) {
    let body = &data[bom_len.min(data.len())..];
    if body.is_empty() {
        return (Vec::new(), false, false);
    }
    let mut spans = Vec::new();
    let mut crlf_count = 0usize;
    let mut lf_count = 0usize;
    let mut start = bom_len;
    let mut ends_with_nl = false;

    match enc {
        Encoding::Utf16Le | Encoding::Utf16Be => {
            let le = enc == Encoding::Utf16Le;
            let nl: [u8; 2] = if le { [b'\n', 0] } else { [0, b'\n'] };
            let cr: [u8; 2] = if le { [b'\r', 0] } else { [0, b'\r'] };
            let mut pos = bom_len;
            while pos + 2 <= data.len() {
                if data[pos..pos + 2] == nl {
                    let mut end = pos;
                    if end >= start + 2 && data[end - 2..end] == cr {
                        end -= 2;
                        crlf_count += 1;
                    } else {
                        lf_count += 1;
                    }
                    spans.push((start as u32, (end - start) as u32));
                    pos += 2;
                    start = pos;
                    ends_with_nl = pos == data.len();
                } else {
                    pos += 2;
                }
            }
            if start < data.len() {
                spans.push((start as u32, (data.len() - start) as u32));
                ends_with_nl = false;
            }
        }
        Encoding::Utf32Le | Encoding::Utf32Be => {
            let le = enc == Encoding::Utf32Le;
            let nl: [u8; 4] = if le {
                [b'\n', 0, 0, 0]
            } else {
                [0, 0, 0, b'\n']
            };
            let cr: [u8; 4] = if le {
                [b'\r', 0, 0, 0]
            } else {
                [0, 0, 0, b'\r']
            };
            let mut pos = bom_len;
            while pos + 4 <= data.len() {
                if data[pos..pos + 4] == nl {
                    let mut end = pos;
                    if end >= start + 4 && data[end - 4..end] == cr {
                        end -= 4;
                        crlf_count += 1;
                    } else {
                        lf_count += 1;
                    }
                    spans.push((start as u32, (end - start) as u32));
                    pos += 4;
                    start = pos;
                    ends_with_nl = pos == data.len();
                } else {
                    pos += 4;
                }
            }
            if start < data.len() {
                spans.push((start as u32, (data.len() - start) as u32));
                ends_with_nl = false;
            }
        }
        _ => {
            for (rel, &b) in body.iter().enumerate() {
                if b == b'\n' {
                    let pos = bom_len + rel;
                    let mut end = pos;
                    if end > start && data[end - 1] == b'\r' {
                        end -= 1;
                        crlf_count += 1;
                    } else {
                        lf_count += 1;
                    }
                    spans.push((start as u32, (end - start) as u32));
                    start = pos + 1;
                    ends_with_nl = start == data.len();
                }
            }
            if start < data.len() {
                spans.push((start as u32, (data.len() - start) as u32));
                ends_with_nl = false;
            }
        }
    }

    let crlf = crlf_count >= lf_count && crlf_count > 0;
    (spans, crlf, ends_with_nl)
}

#[derive(Default, Clone, Copy)]
struct PadStats {
    non_empty: u32,
    left_space: u32,
    full_digits: u32,
    has_leading_zero: bool,
}

/// Read fixed-width bytes into `sink` and capture exact `FixedShape` metadata for round-trip Save.
pub(crate) fn read_shaped(
    data: Arc<Vec<u8>>,
    starts: &[u32],
    keep_spaces: bool,
    progress: &Progress,
    sink: &mut Sink,
) -> Result<FixedShape, Error> {
    let det = encoding::detect(&data);
    let bom = det.bom_len > 0;
    let body = &data[det.bom_len.min(data.len())..];
    let (decoded, _) = encoding::decode_all(body, det.encoding);

    let (mut all_spans, crlf, trailing_newline) = if is_stateful(det.encoding) {
        (
            Vec::new(),
            decoded.contains("\r\n"),
            decoded.ends_with('\n'),
        )
    } else {
        scan_raw_spans(&data, det.bom_len, det.encoding)
    };

    // Match `fixed::lines`: if decoded ends with '\n', drop the trailing empty element after it.
    let raw_lines_iter: Vec<&str> = {
        let mut v: Vec<&str> = lines(&decoded).collect();
        if decoded.ends_with('\n') && v.last() == Some(&"") {
            v.pop();
        }
        v
    };

    let starts = if starts.is_empty() {
        guess_starts(raw_lines_iter.iter().copied())
    } else {
        normalize(starts)?
    };
    let ncols = starts.len();
    sink.set_min_cols(ncols as u32);

    progress.start(decoded.len().max(1) as u64);
    let mut row = Vec::new();
    let mut offs = Vec::new();
    let mut bytes = Vec::new();
    let mut since_report = 0u64;
    let mut rows_since = 0u32;

    let mut max_line_chars = 0usize;
    let mut non_empty_lines = 0usize;
    let mut line_char_counts: Vec<usize> = Vec::with_capacity(raw_lines_iter.len().min(2048));
    let mut pad_stats = vec![PadStats::default(); ncols];

    for (idx, line) in raw_lines_iter.iter().enumerate() {
        if sink.full() {
            break;
        }
        since_report += line.len() as u64 + 1;
        rows_since += 1;
        if rows_since >= 4096 {
            progress.step(since_report)?;
            since_report = 0;
            rows_since = 0;
        }
        if !line.trim().is_empty() {
            let exp = expand_tabs(line);
            let char_len = exp.chars().count();
            max_line_chars = max_line_chars.max(char_len);
            non_empty_lines += 1;
            if line_char_counts.len() < 2048 {
                line_char_counts.push(char_len);
            }
            // Sample padding styles from the first 2,000 non-empty lines.
            if idx < 2_000 {
                offs.clear();
                offs.extend(exp.char_indices().map(|(i, _)| i));
                let at = |c: u32| offs.get(c as usize).copied().unwrap_or(exp.len());
                for c in 0..ncols {
                    let a = at(starts[c]);
                    let b = if c + 1 < ncols {
                        at(starts[c + 1])
                    } else {
                        exp.len()
                    };
                    let raw_cell = &exp[a.min(exp.len())..b.min(exp.len()).max(a.min(exp.len()))];
                    let trimmed = raw_cell.trim();
                    if trimmed.is_empty() {
                        continue;
                    }
                    let st = &mut pad_stats[c];
                    st.non_empty += 1;
                    if raw_cell.starts_with(' ') && !raw_cell.ends_with(' ') {
                        st.left_space += 1;
                    }
                    let col_w = if c + 1 < ncols {
                        (starts[c + 1] - starts[c]) as usize
                    } else {
                        raw_cell.chars().count()
                    };
                    if raw_cell.len() == col_w
                        && col_w >= 2
                        && raw_cell.bytes().all(|b| b.is_ascii_digit())
                    {
                        st.full_digits += 1;
                        if raw_cell.starts_with('0') {
                            st.has_leading_zero = true;
                        }
                    }
                }
            }
        }
        if line.is_empty() {
            sink.empty_rows(1);
            continue;
        }
        split_line_with(line, &starts, keep_spaces, &mut offs, &mut bytes, &mut row);
        sink.row(&row)?;
    }
    if since_report > 0 {
        progress.step(since_report)?;
    }

    let mut widths = Vec::with_capacity(ncols);
    for c in 0..ncols {
        let w = if c + 1 < ncols {
            starts[c + 1] - starts[c]
        } else {
            (max_line_chars as u32).saturating_sub(starts[c])
        };
        widths.push(w);
    }

    let last_w = *widths.last().unwrap_or(&0);
    let last_padded = if last_w == 0 || non_empty_lines == 0 {
        false
    } else {
        let target = starts[ncols - 1] as usize + last_w as usize;
        let matching = line_char_counts.iter().filter(|&&l| l == target).count();
        matching * 10 >= line_char_counts.len() * 9
    };

    let col_pad: Vec<PadStyle> = pad_stats
        .iter()
        .map(|st| {
            if st.non_empty == 0 {
                PadStyle::RightSpace
            } else if st.has_leading_zero && st.full_digits * 5 >= st.non_empty * 4 {
                PadStyle::LeftZero
            } else if st.left_space * 5 >= st.non_empty * 4 {
                PadStyle::LeftSpace
            } else {
                PadStyle::RightSpace
            }
        })
        .collect();

    // Split `all_spans` into base rows kept by Sink vs trailing blank/whitespace-only lines dropped by Sink.
    let kept_rows = sink.row_count() as usize;
    let trailing_blank_spans = if all_spans.len() > kept_rows {
        all_spans.split_off(kept_rows)
    } else {
        Vec::new()
    };

    Ok(FixedShape {
        starts,
        widths,
        last_padded,
        col_pad,
        keep_spaces,
        encoding: det.encoding,
        bom,
        crlf,
        trailing_newline,
        raw_bytes: data,
        line_spans: all_spans,
        trailing_blank_spans,
    })
}

fn format_fixed_cell(
    val: &str,
    row_num: u64,
    col_num: usize,
    width: u32,
    pad: PadStyle,
    fixed_width: bool,
    out: &mut String,
) -> Result<(), Error> {
    if val.contains('\r') || val.contains('\n') || val.contains('\t') {
        let what = if val.contains('\t') {
            "a tab"
        } else {
            "a line break"
        };
        return Err(Error::Invalid(format!(
            "row {row_num}, column {col_num} contains {what}, which cannot be saved in a fixed-width file: remove it or use Save As to write a delimited file"
        )));
    }
    if !fixed_width {
        out.push_str(val);
        return Ok(());
    }
    let w = width as usize;
    let chars = val.chars().count();
    if chars > w {
        return Err(Error::Invalid(format!(
            "row {row_num}, column {col_num} is {chars} characters long, which does not fit in this column's fixed width of {w} — shorten it or use Save As to write a delimited file"
        )));
    }
    let gap = w - chars;
    if val.is_empty() {
        for _ in 0..w {
            out.push(' ');
        }
    } else if pad == PadStyle::LeftZero && val.bytes().all(|b| b.is_ascii_digit()) {
        for _ in 0..gap {
            out.push('0');
        }
        out.push_str(val);
    } else if pad == PadStyle::LeftSpace {
        for _ in 0..gap {
            out.push(' ');
        }
        out.push_str(val);
    } else {
        out.push_str(val);
        for _ in 0..gap {
            out.push(' ');
        }
    }
    Ok(())
}

impl Document {
    pub fn set_fixed_shape(&mut self, shape: Option<FixedShape>) {
        self.fixed_shape = shape.map(Arc::new);
    }

    pub fn fixed_shape(&self) -> Option<&FixedShape> {
        self.fixed_shape.as_deref()
    }

    /// Why this document cannot be saved back in its original fixed-width layout, if any.
    pub fn fixed_refuse(&self) -> Option<String> {
        let shape = self.fixed_shape.as_deref()?;
        let ncols = shape.widths.len() as u32;
        if self.col_count() != ncols {
            return Some(
                "columns were added or removed, so this cannot be saved back in the original fixed-width layout"
                    .into(),
            );
        }
        for c in 0..ncols {
            if self.physical_col(c) != Some(c) {
                return Some(
                    "columns were moved, so this cannot be saved back in the original fixed-width layout"
                        .into(),
                );
            }
        }
        None
    }

    /// Write the document to `path` in its exact fixed-width layout (untouched rows byte-for-byte,
    /// edited cells padded to their fixed widths, overflows refused). Never drops filtered/hidden rows.
    pub fn write_fixed(&self, path: &Path, progress: &Progress) -> Result<u64, Error> {
        self.ready_for_bulk()?;
        let shape = self.fixed_shape.as_deref().ok_or_else(|| {
            Error::Invalid("this tab did not come from a fixed-width file".into())
        })?;
        if let Some(why) = self.fixed_refuse() {
            return Err(Error::Invalid(format!(
                "{why}: use Save As to write a delimited file"
            )));
        }

        let ncols = shape.widths.len();
        let total = self.total_rows();
        progress.start(total.max(1));

        let nl_str = if shape.crlf { "\r\n" } else { "\n" };
        let mut nl_bytes = Vec::new();
        encoding::encode(nl_str, shape.encoding, &mut nl_bytes).map_err(|u| {
            Error::Invalid(format!(
                "cannot encode line break ({}) in {}",
                u.0,
                shape.encoding.name()
            ))
        })?;

        crate::save::write_atomic(path, |w| {
            if shape.bom {
                w.write_all(shape.encoding.bom())?;
            }
            let mut line_buf = String::new();
            let mut enc_buf = Vec::new();
            let mut orig_offs = Vec::new();
            let mut wrote_any = false;
            let mut step = 0u64;

            for pos in 0..total {
                if wrote_any {
                    w.write_all(&nl_bytes)?;
                }
                wrote_any = true;
                step += 1;
                if step >= 4096 {
                    progress.step(step)?;
                    step = 0;
                }

                let row_id = self.id_of_pos(pos);
                let orig_span = row_id.and_then(|id| shape.line_spans.get(id as usize).copied());
                let untouched = row_id.is_some_and(|id| !self.is_edited(id));

                if untouched {
                    if let Some((off, len)) = orig_span {
                        let a = off as usize;
                        let b = a + len as usize;
                        w.write_all(&shape.raw_bytes[a..b])?;
                        continue;
                    }
                }

                let vals = self.row_values_doc(pos)?;
                let orig_expanded = orig_span.map(|(off, len)| {
                    let a = off as usize;
                    let b = a + len as usize;
                    let (dec, _) = encoding::decode_all(&shape.raw_bytes[a..b], shape.encoding);
                    expand_tabs(&dec).into_owned()
                });
                if let Some(ref orig) = orig_expanded {
                    orig_offs.clear();
                    orig_offs.extend(orig.char_indices().map(|(i, _)| i));
                }

                line_buf.clear();
                for c in 0..ncols {
                    let val = vals.get(c).map(String::as_str).unwrap_or("");
                    // If this is an edited base row and this specific cell is unchanged, keep its exact raw slice.
                    if let Some(ref orig) = orig_expanded {
                        let at =
                            |ch: u32| orig_offs.get(ch as usize).copied().unwrap_or(orig.len());
                        let a = at(shape.starts[c]);
                        let b = if c + 1 < ncols {
                            at(shape.starts[c + 1])
                        } else {
                            orig.len()
                        };
                        let raw_slice =
                            &orig[a.min(orig.len())..b.min(orig.len()).max(a.min(orig.len()))];
                        let parsed = if shape.keep_spaces {
                            raw_slice
                        } else {
                            raw_slice.trim()
                        };
                        let exact_width =
                            c + 1 == ncols || raw_slice.chars().count() == shape.widths[c] as usize;
                        if parsed == val && exact_width {
                            line_buf.push_str(raw_slice);
                            continue;
                        }
                    }
                    let is_fixed = c + 1 < ncols || shape.last_padded;
                    format_fixed_cell(
                        val,
                        pos + 1,
                        c + 1,
                        shape.widths[c],
                        shape.col_pad[c],
                        is_fixed,
                        &mut line_buf,
                    )?;
                }

                enc_buf.clear();
                encoding::encode(&line_buf, shape.encoding, &mut enc_buf).map_err(|u| {
                    Error::Invalid(format!(
                        "row {} contains '{}' which cannot be saved in {}",
                        pos + 1,
                        u.0,
                        shape.encoding.name()
                    ))
                })?;
                w.write_all(&enc_buf)?;
            }

            // Preserve any trailing blank/whitespace-only lines dropped by Sink on import.
            for &(off, len) in &shape.trailing_blank_spans {
                if wrote_any {
                    w.write_all(&nl_bytes)?;
                }
                wrote_any = true;
                let a = off as usize;
                let b = a + len as usize;
                w.write_all(&shape.raw_bytes[a..b])?;
            }

            if wrote_any && shape.trailing_newline {
                w.write_all(&nl_bytes)?;
            }
            if step > 0 {
                progress.step(step)?;
            }
            Ok(total)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn split(line: &str, starts: &[u32]) -> Vec<String> {
        let mut out = Vec::new();
        split_line(line, starts, false, &mut out);
        out
    }

    #[test]
    fn guesses_columns_with_blank_cells() {
        let text = "Name       City        Amount\n\
                    Ada        London         120\n\
                    Grace                    1500\n\
                    Linus      Helsinki          \n\
                    Ken        New York        33\n";
        let starts = guess_starts(lines(text));
        assert_eq!(starts, vec![0, 11, 23]);
        assert_eq!(
            split("Grace                    1500", &starts),
            ["Grace", "", "1500"]
        );
        assert_eq!(
            split("Ken        New York        33", &starts),
            ["Ken", "New York", "33"]
        );
        assert_eq!(
            split("Linus      Helsinki", &starts),
            ["Linus", "Helsinki", ""]
        );
        assert_eq!(split("", &starts), ["", "", ""]);
    }

    #[test]
    fn splits_by_characters_and_tabs() {
        assert_eq!(split("héllo wörld", &[0, 6]), ["héllo", "wörld"]);
        assert_eq!(split("日本語abc", &[0, 3]), ["日本語", "abc"]);
        assert_eq!(split("a\tb", &[0, 8]), ["a", "b"]);
        assert_eq!(split("abc", &[0, 1, 2, 3, 9]), ["a", "b", "c", "", ""]);
        let mut out = Vec::new();
        split_line(" a  b ", &[0, 3], true, &mut out);
        assert_eq!(out, [" a ", " b "]);
        assert_eq!(normalize(&[5, 2, 5]).unwrap(), vec![0, 2, 5]);
    }

    #[test]
    fn reads_into_a_table() {
        let mut sink = Sink::new(None);
        read(
            "id  name\n1   x\n22  yy\n\n",
            &[],
            false,
            &Progress::new(),
            &mut sink,
        )
        .unwrap();
        let t = sink.finish();
        let d = t.into_document().unwrap();
        assert_eq!(d.row_count(), 3);
        assert_eq!(d.row_values(2).unwrap(), ["22", "yy"]);
    }

    #[test]
    fn export_then_import_gives_the_same_table() {
        use crate::export::{ExportFormat, ExportOptions};
        let d = crate::Document::from_bytes(
            "name,city,n\r\nAda,London,1\r\nGrace,,22\r\nLinus,\"New\nYork\",\r\n"
                .as_bytes()
                .to_vec(),
            crate::OpenOptions::default(),
            Some("csv"),
        )
        .unwrap();
        let mut out = Vec::new();
        let o = ExportOptions {
            format: ExportFormat::FixedWidth,
            ..Default::default()
        };
        d.export(&mut out, &o, None, &crate::Progress::new())
            .unwrap();
        let text = String::from_utf8(out).unwrap();
        assert_eq!(text.lines().next().unwrap(), "name  city     n");
        let mut sink = Sink::new(None);
        read(&text, &[], false, &Progress::new(), &mut sink).unwrap();
        let back = sink.finish().into_document().unwrap();
        assert_eq!(back.row_values(2).unwrap(), ["Grace", "", "22"]);
        assert_eq!(back.row_values(3).unwrap()[..2], ["Linus", "New York"]);
    }

    #[test]
    fn detects_fixed_width_and_rejects_delimited_or_prose() {
        // Packed fixed-width records with no spaces between segments (made-up voter history shape).
        let packed = "0001234520241105GEY001A\r\n\
                      0001234620241105GEN002B\r\n\
                      0001234720240507PRY001A\r\n\
                      0001234820221108GEY003C\r\n";
        assert!(looks_fixed_width(packed.as_bytes(), Some("txt")));

        // Space-padded fixed-width with uniform lengths.
        let padded = "Ann       Ames      01234\n\
                      Bob       Cody      82414\n\
                      Cy        Dell      50010\n\
                      Di        Elk       97436\n";
        assert!(looks_fixed_width(padded.as_bytes(), Some("txt")));

        // Space-padded fixed-width with trailing spaces trimmed (varying lengths, aligned multi-space gaps).
        let trimmed = "Ann       Ames      OH\n\
                       Robert    CharlestonWV\n\
                       Cy        Dell      TX\n\
                       Diana     Elkton    MD\n";
        assert!(looks_fixed_width(trimmed.as_bytes(), Some("txt")));

        // Shorter header line followed by uniform packed records.
        let with_header = "VOTER_HISTORY\r\n\
                           0001234520241105GEY001A\r\n\
                           0001234620241105GEN002B\r\n\
                           0001234720240507PRY001A\r\n";
        assert!(looks_fixed_width(with_header.as_bytes(), Some("txt")));

        // Indented single-column prose/code must NOT trigger Signal B.
        let indented = "    first line of a note here\n\
                            second line is much longer than the first\n\
                            third line\n\
                            fourth line of indented text\n";
        assert!(!looks_fixed_width(indented.as_bytes(), Some("txt")));

        // Delimited .txt files (even with identical line lengths!) must NOT be treated as fixed-width.
        let csv_same_len = "id,name,state,zip12\n\
                            01,Anna,OH,45402\n\
                            02,Bert,CA,90210\n\
                            03,Cora,TX,73301\n";
        assert!(!looks_fixed_width(csv_same_len.as_bytes(), Some("txt")));

        let tsv_same_len = "01\tAnna\tOH\t45402\n\
                            02\tBert\tCA\t90210\n\
                            03\tCora\tTX\t73301\n\
                            04\tDave\tNY\t10001\n";
        assert!(!looks_fixed_width(tsv_same_len.as_bytes(), Some("txt")));

        let pipe_same_len = "01|Anna|OH|45402\n\
                             02|Bert|CA|90210\n\
                             03|Cora|TX|73301\n\
                             04|Dave|NY|10001\n";
        assert!(!looks_fixed_width(pipe_same_len.as_bytes(), Some("txt")));

        // Plain prose, short list, empty, binary/NUL -> false.
        let prose = "This is a plain text document.\n\
                     It has sentences of varying lengths.\n\
                     Nothing here is lined up in columns.\n\
                     Just normal writing.\n";
        assert!(!looks_fixed_width(prose.as_bytes(), Some("txt")));
        assert!(!looks_fixed_width(b"apple\npeach\ngrape\n", Some("txt")));
        assert!(!looks_fixed_width(b"", Some("txt")));
        assert!(!looks_fixed_width(
            b"abc\0def\nabc\0def\nabc\0def\n",
            Some("txt")
        ));

        // UTF-16LE BOM fixed-width (including a >64KB sample truncated mid-line).
        let mut utf16 = vec![0xFFu8, 0xFEu8];
        let row = "0001234520241105GEY001A\r\n";
        for _ in 0..2000 {
            for u in row.encode_utf16() {
                utf16.extend_from_slice(&u.to_le_bytes());
            }
        }
        assert!(utf16.len() > detect::HEAD_BYTES);
        assert!(looks_fixed_width(&utf16, Some("txt")));

        // Documented Signal A trade-off: uniform 32-char hex hashes with no delimiter trigger Signal A.
        let hashes = "0123456789abcdef0123456789abcdef\n\
                      fedcba9876543210fedcba9876543210\n\
                      aabbccddeeff00112233445566778899\n";
        assert!(looks_fixed_width(hashes.as_bytes(), Some("txt")));
    }

    #[test]
    fn read_honours_cancel() {
        let mut text = String::new();
        for i in 0..5000 {
            text.push_str(&format!("{i:08}NAME{i:06}\n"));
        }
        let p = Progress::new();
        p.cancel.store(true, std::sync::atomic::Ordering::SeqCst);
        let mut sink = Sink::new(None);
        let err = read(&text, &[0, 8], false, &p, &mut sink).unwrap_err();
        assert!(matches!(err, Error::Cancelled));
    }

    #[test]
    fn smart_guess_splits_packed_segments_and_dates() {
        // Packed records: 8-digit ID + YYYYMMDD date + 3 letters + 3 digits + 1 letter.
        let mut text = String::new();
        for i in 0..20 {
            let day = (i % 28) + 1;
            let code = if i % 2 == 0 { "GEY" } else { "PRN" };
            let flag = if i % 3 == 0 { 'A' } else { 'B' };
            text.push_str(&format!("{i:08}202411{day:02}{code}{i:03}{flag}\n"));
        }
        assert_eq!(guess_starts(lines(&text)), vec![0, 8, 16, 19, 22]);

        // Packed records with MMDDYYYY date.
        let mut mdy = String::new();
        for i in 0..10 {
            let day = (i % 28) + 1;
            mdy.push_str(&format!("{i:08}11{day:02}2024GE\n"));
        }
        assert_eq!(guess_starts(lines(&mdy)), vec![0, 8, 16]);

        // Hyphenated dates stay whole (never split on '-').
        let mut hyph = String::new();
        for i in 0..10 {
            let day = (i % 28) + 1;
            hyph.push_str(&format!("{i:05}  2024-11-{day:02}  OH\n"));
        }
        assert_eq!(guess_starts(lines(&hyph)), vec![0, 7, 19]);

        // Packed numeric fields: constant 2-digit prefix `12` + zero-padded `0000{i:05}` splits
        // at 2 (Tier 3d), and back-to-back zero-padded/fixed-prefix integers split at 24 (Tier 3c),
        // while 1-digit prefixes `100000000{a:03}` and `20000{b:05}` remain whole.
        let mut packed_nums = String::new();
        for i in 0..30 {
            packed_nums.push_str(&format!(
                "120000{i:05}V100000000{a:03}20000{b:05}GEN {f} \n",
                a = 100 + (i % 7),
                b = 10000 + i * 37,
                f = ['A', 'B', 'C'][i % 3],
            ));
        }
        assert_eq!(
            guess_starts(lines(&packed_nums)),
            vec![0, 2, 11, 12, 24, 34, 38]
        );
    }

    #[test]
    fn smart_guess_splits_constant_prefix_before_leading_zeros() {
        // 1. Made-up packed record with 2-digit prefix, zero-padded ID, letter, two dates, time, code, space, flag.
        let mut rows = String::new();
        for i in 0..100 {
            let id = 12345 + i;
            let day = (i % 28) + 1;
            let hh = 10 + (i % 12);
            let mm = i % 60;
            let ss = (i * 7) % 60;
            let flag = if i % 2 == 0 { 'N' } else { 'Y' };
            rows.push_str(&format!(
                "440000{id:05}R1103202612{day:02}2026{hh:02}{mm:02}{ss:02}ABC {flag}\n"
            ));
        }
        assert_eq!(
            guess_starts(lines(&rows)),
            vec![0, 2, 11, 12, 20, 28, 34, 38]
        );

        // 2. Leading-zero 2-digit prefix (`04` + `0000{id:05}`).
        let lead_zero: String = (0..30)
            .map(|i| format!("040000{:05}\n", 12345 + i))
            .collect();
        assert_eq!(guess_starts(lines(&lead_zero)), vec![0, 2]);

        // 3. 3-digit prefix (`123` + `0000{id:05}`).
        let three_digit: String = (0..30)
            .map(|i| format!("1230000{:05}\n", 12345 + i))
            .collect();
        assert_eq!(guess_starts(lines(&three_digit)), vec![0, 3]);

        // 4. Prefix after a date boundary (`20241105` + `44` + `0000{id:05}`).
        let after_date: String = (0..30)
            .map(|i| format!("20241105440000{:05}\n", 12345 + i))
            .collect();
        assert_eq!(guess_starts(lines(&after_date)), vec![0, 8, 10]);

        // 5. Minimum length 6 (`44` + `00` + 2 varying digits).
        let min_len: String = (0..30).map(|i| format!("4400{:02}\n", 10 + i)).collect();
        assert_eq!(guess_starts(lines(&min_len)), vec![0, 2]);

        // 6. Negative cases:
        //    - 1-digit prefix
        let one_digit: String = (0..30)
            .map(|i| format!("100000000{:03}\n", 100 + i))
            .collect();
        assert_eq!(guess_starts(lines(&one_digit)), vec![0]);

        //    - Prefix ending in `0`
        let end_zero: String = (0..30)
            .map(|i| format!("300000{:05}\n", 12345 + i))
            .collect();
        assert_eq!(guess_starts(lines(&end_zero)), vec![0]);

        //    - All-zeros prefix
        let all_zero: String = (0..30)
            .map(|i| format!("000000{:05}\n", 12345 + i))
            .collect();
        assert_eq!(guess_starts(lines(&all_zero)), vec![0]);

        //    - Single `'0'` after prefix
        let single_zero: String = (0..30)
            .map(|i| format!("440{:08}\n", 12345678 + i * 1_111_111))
            .collect();
        assert_eq!(guess_starts(lines(&single_zero)), vec![0]);

        //    - Small sample (`n = 10` < 20)
        let small: String = (0..10)
            .map(|i| format!("440000{:05}\n", 12345 + i))
            .collect();
        assert_eq!(guess_starts(lines(&small)), vec![0]);

        // 7. Regression cases:
        //    - Cross-date false split (`20241105` + `4` + `000` + 4 varying digits must NOT split at 9).
        let cross_date: String = (0..30)
            .map(|i| format!("202411054000{:04}\n", 1234 + i * 111))
            .collect();
        assert_eq!(guess_starts(lines(&cross_date)), vec![0, 8]);

        //    - Tail-check leak across date boundary (`4400` + `11032026` + varying time must NOT split at 2).
        let tail_leak: String = (0..30)
            .map(|i| {
                let hh = 10 + (i % 12);
                let mm = i % 60;
                let ss = (i * 7) % 60;
                format!("440011032026{hh:02}{mm:02}{ss:02}\n")
            })
            .collect();
        assert_eq!(guess_starts(lines(&tail_leak)), vec![0, 4, 12]);
    }

    #[test]
    fn round_trip_save_preserves_bytes_padding_and_refuses_overflow() {
        use crate::import::{import_fixed_shaped, ImportFormat, ImportOptions};
        let dir = std::env::temp_dir().join(format!("nde-fw-rt-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("packed.txt");

        // Packed fixed-width with zero-padded ID (8), date (8), code (3), right-aligned qty (4), trailing blank line, CRLF.
        let orig = b"0001234520241105GEY  12\r\n\
                     0001234620241105PRN 105\r\n\
                     0001234720240507GEY   7\r\n\
                     \r\n";
        let opts = ImportOptions {
            format: Some(ImportFormat::FixedWidth),
            starts: vec![0, 8, 16, 19],
            keep_spaces: false,
            ..Default::default()
        };
        let (table, shape) =
            import_fixed_shaped(Arc::new(orig.to_vec()), &opts, &Progress::new()).unwrap();
        assert_eq!(shape.widths, vec![8, 8, 3, 4]);
        assert!(shape.last_padded);
        assert_eq!(
            shape.col_pad,
            vec![
                PadStyle::LeftZero,
                PadStyle::RightSpace,
                PadStyle::RightSpace,
                PadStyle::LeftSpace
            ]
        );
        let mut doc = table.into_document().unwrap();
        doc.set_fixed_shape(Some(shape));
        assert_eq!(doc.fixed_refuse(), None);

        // 0-edit save is 100% byte-for-byte identical (including trailing blank line and CRLF).
        doc.write_fixed(&path, &Progress::new()).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), orig);

        // Edit row 2 col 1 (shorter digits -> zero-padded) and col 4 (shorter -> left-space-padded);
        // rows 1 and 3 stay byte-for-byte identical.
        doc.set_cell(1, 0, "42".into()).unwrap();
        doc.set_cell(1, 3, "9".into()).unwrap();
        doc.write_fixed(&path, &Progress::new()).unwrap();
        let after = std::fs::read(&path).unwrap();
        let want = b"0001234520241105GEY  12\r\n\
                     0000004220241105PRN   9\r\n\
                     0001234720240507GEY   7\r\n\
                     \r\n";
        assert_eq!(after, want);

        // Filter hides rows 1 and 3, yet saving MUST preserve all rows (including filtered-out rows).
        doc.set_filter(&crate::filter::FilterSpec {
            columns: vec![crate::filter::ColumnFilter {
                col: 2,
                rule: crate::filter::Rule::Values {
                    values: vec!["PRN".into()],
                    blanks: false,
                },
                enabled: true,
                negate: false,
                name: None,
            }],
            keep_first: false,
            read: Default::default(),
            combine: Default::default(),
            invert: false,
        })
        .unwrap();
        assert_eq!(doc.row_count(), 1);
        doc.write_fixed(&path, &Progress::new()).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), want);
        doc.clear_filter();

        // Overflowing edit (> fixed width) MUST be refused and leave the file untouched.
        doc.set_cell(0, 2, "TOOLONG".into()).unwrap();
        let err = doc.write_fixed(&path, &Progress::new()).unwrap_err();
        assert!(
            err.to_string().contains("fixed width of 3"),
            "unexpected err: {err}"
        );
        assert_eq!(std::fs::read(&path).unwrap(), want);

        // Line break or tab in cell MUST be refused.
        doc.set_cell(0, 2, "A\nB".into()).unwrap();
        let err = doc.write_fixed(&path, &Progress::new()).unwrap_err();
        assert!(err.to_string().contains("line break"));
        doc.set_cell(0, 2, "A\tB".into()).unwrap();
        let err = doc.write_fixed(&path, &Progress::new()).unwrap_err();
        assert!(err.to_string().contains("a tab"));
        doc.set_cell(0, 2, "GEY".into()).unwrap();

        // Short original row + edit to a later column MUST pad earlier columns to exact width (never shift left).
        let short_orig = b"Alice     OH   45402\r\nBob\r\n";
        let short_opts = ImportOptions {
            format: Some(ImportFormat::FixedWidth),
            starts: vec![0, 10, 15],
            keep_spaces: false,
            ..Default::default()
        };
        let (st, ss) =
            import_fixed_shaped(Arc::new(short_orig.to_vec()), &short_opts, &Progress::new())
                .unwrap();
        let mut sdoc = st.into_document().unwrap();
        sdoc.set_fixed_shape(Some(ss));
        sdoc.set_cell(1, 2, "90210".into()).unwrap();
        let spath = dir.join("short.txt");
        sdoc.write_fixed(&spath, &Progress::new()).unwrap();
        assert_eq!(
            std::fs::read(&spath).unwrap(),
            b"Alice     OH   45402\r\nBob            90210\r\n"
        );

        // Adding a column sets fixed_refuse and refuses write_fixed.
        doc.insert_cols(1, 1).unwrap();
        assert!(doc.fixed_refuse().is_some());
        assert!(doc.write_fixed(&path, &Progress::new()).is_err());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn round_trip_utf16_bom_and_empty_last_column() {
        use crate::import::{import_fixed_shaped, ImportFormat, ImportOptions};
        let dir = std::env::temp_dir().join(format!("nde-fw-u16-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("u16.txt");

        // UTF-16LE with BOM and an all-empty last column (width 0 at start 10).
        let text = "Alice     \r\nBob       \r\nCy        \r\n";
        let mut raw = vec![0xFFu8, 0xFEu8];
        for u in text.encode_utf16() {
            raw.extend_from_slice(&u.to_le_bytes());
        }
        let opts = ImportOptions {
            format: Some(ImportFormat::FixedWidth),
            starts: vec![0, 10],
            keep_spaces: false,
            ..Default::default()
        };
        let (table, shape) =
            import_fixed_shaped(Arc::new(raw.clone()), &opts, &Progress::new()).unwrap();
        assert!(!shape.last_padded);
        let mut doc = table.into_document().unwrap();
        doc.set_fixed_shape(Some(shape));
        // Must NOT refuse even though col 2 is blank on every row!
        assert_eq!(doc.fixed_refuse(), None);
        doc.write_fixed(&path, &Progress::new()).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), raw);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn smart_guess_handles_rare_overflow_without_splitting_right_aligned_numbers() {
        // 19 rows have a space at position 9 before left-aligned state at 10; 1 long name fills position 9.
        // Columns 13..19 hold right-aligned numbers (0..306 plus one 123456) which must not split internally.
        let mut text = String::new();
        for i in 0..19 {
            let tag = ['A', 'B', 'C', 'D'][i % 4];
            text.push_str(&format!("Alice{tag}    OH {:>6}\n", i * 17));
        }
        text.push_str("BartholomXOH 123456\n");
        let starts = guess_starts(lines(&text));
        assert!(starts.contains(&10), "expected split at 10, got {starts:?}");
        // Right-aligned numbers in cols 13..19 must not be split internally.
        assert!(!starts.iter().any(|&s| s > 13 && s < 19), "got {starts:?}");
    }

    #[test]
    fn odd_input_never_panics() {
        for text in [
            "",
            "\n\n",
            "   ",
            "a",
            "\t\t\tx",
            "é\u{0}\r\r\n z",
            &"x ".repeat(20_000),
        ] {
            let s = guess_starts(lines(text));
            let mut out = Vec::new();
            for l in lines(text) {
                split_line(l, &s, false, &mut out);
                split_line(l, &[0, 1, 1000, 3], false, &mut out);
            }
        }
    }
}
