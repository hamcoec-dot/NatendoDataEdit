//! Fixed-width text: columns sit at character positions, padded with
//! spaces. Column starts are guessed from the positions where every line
//! has a space, and can be set by hand. Tabs count as moving to the next
//! multiple of 8.

use std::borrow::Cow;
use std::collections::HashMap;

use crate::table::Sink;
use crate::{detect, encoding, Error, Progress};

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

    /// True when >= 98% of digits at this position are the same single digit (e.g. leading zeros or a fixed prefix).
    fn is_constant_digit(self) -> bool {
        if self.digits == 0 {
            return false;
        }
        let max_d = self.digit_counts.iter().copied().max().unwrap_or(0);
        max_d * 50 >= self.digits * 49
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
/// 3. Packed-segment boundaries: strict digit <-> letter transitions and embedded 8-digit dates
///    (`YYYYMMDD` / `MMDDYYYY`) inside longer digit runs (when >= 5 lines).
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
            // followed immediately by >= 2 constant digits followed later by a varying digit marks
            // the start of a new zero-padded or fixed-prefix numeric field.
            if n >= 20 && end - start >= 6 {
                for i in (start + 1)..(end - 2) {
                    if split[i] || date_mask[i] {
                        continue;
                    }
                    if !stats[i - 1].is_constant_digit()
                        && stats[i].is_constant_digit()
                        && stats[i + 1].is_constant_digit()
                        && (i + 2..end).any(|j| !date_mask[j] && !stats[j].is_constant_digit())
                    {
                        split[i] = true;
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

        // Packed numeric fields: two zero-padded/fixed-prefix integers back-to-back (Tier 3c).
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
            vec![0, 11, 12, 24, 34, 38]
        );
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
