//! The search of the Open recent and Recovery files boxes: words, `OR`,
//! `NOT`, brackets, "phrases", `*` and `?`, and the fields `name:`,
//! `folder:`, `ext:`, `opened:` / `saved:` and `size:`.
//!
//! Safe by construction: a small hand-written parser (no regex engine), at
//! most 500 characters, 20 terms and 5 levels of brackets, and a wildcard
//! matcher that looks for each piece between stars once, left to right, so
//! its time is at most text length x pattern length. A mistake in the query
//! never fails: it gives a one-line hint and the whole text is searched as
//! plain words (every symbol literal). Nothing here reads a file, logs or
//! keeps the text.

pub const MAX_CHARS: usize = 500;
pub const MAX_TERMS: usize = 20;
pub const MAX_DEPTH: usize = 5;
const DAY_MS: i64 = 86_400_000;

/// Lower case without accents: how texts and patterns are compared.
pub fn fold(s: &str) -> String {
    crate::clean::fold_accents(&s.to_lowercase()).into_owned()
}

/// What the parser needs to know about the caller.
#[derive(Debug, Clone, Copy)]
pub struct Options {
    /// Now, in milliseconds since 1970.
    pub now_ms: i64,
    /// Minutes the local time is ahead of UTC.
    pub tz_min: i32,
    /// Whether rows have a size (`size:` is a mistake where they do not).
    pub size_ok: bool,
}

/// One thing to test. Every text is already folded ([`fold`]).
#[derive(Debug, Clone, Copy, Default)]
pub struct Row<'a> {
    /// Folder and name together.
    pub path: &'a str,
    pub name: &'a str,
    pub folder: &'a str,
    /// The file type without the dot.
    pub ext: &'a str,
    /// When it was opened or saved (ms since 1970), if known.
    pub when: Option<i64>,
    pub size: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Pc {
    Lit(char),
    Any,
}

/// A run of letters and `?` between stars.
#[derive(Debug, Clone)]
struct Seg {
    chars: Vec<Pc>,
    /// The text itself when it has no `?` (found with a plain search).
    lit: Option<String>,
}

#[derive(Debug, Clone)]
struct Pat {
    segs: Vec<Seg>,
    a_start: bool,
    a_end: bool,
}

fn seg_of(chars: Vec<Pc>) -> Seg {
    let lit = chars
        .iter()
        .map(|c| match c {
            Pc::Lit(l) => Some(*l),
            Pc::Any => None,
        })
        .collect::<Option<String>>();
    Seg { chars, lit }
}

impl Pat {
    /// `wild`: `*` and `?` are wildcards. `anchored`: the whole text must
    /// match (otherwise the pattern may match anywhere inside it).
    fn compile(text: &str, wild: bool, anchored: bool) -> Pat {
        let mut segs = Vec::new();
        let mut cur: Vec<Pc> = Vec::new();
        let (mut lead, mut trail, mut first) = (false, false, true);
        for c in fold(text).chars() {
            if wild && c == '*' {
                if !cur.is_empty() {
                    segs.push(seg_of(std::mem::take(&mut cur)));
                }
                lead |= first;
                trail = true;
            } else {
                cur.push(if wild && c == '?' {
                    Pc::Any
                } else {
                    Pc::Lit(c)
                });
                trail = false;
            }
            first = false;
        }
        if !cur.is_empty() {
            segs.push(seg_of(cur));
        }
        Pat {
            segs,
            a_start: anchored && !lead,
            a_end: anchored && !trail,
        }
    }

    fn is_match(&self, text: &str) -> bool {
        let n = self.segs.len();
        let mut pos = 0;
        for (i, s) in self.segs.iter().enumerate() {
            let first = i == 0 && self.a_start;
            let last = i == n - 1 && self.a_end;
            if first {
                let Some(e) = match_at(text, 0, s) else {
                    return false;
                };
                if last && e != text.len() {
                    return false;
                }
                pos = e;
            } else if last {
                let k = s.chars.len();
                let Some((start, _)) = text.char_indices().rev().nth(k - 1) else {
                    return false;
                };
                return start >= pos && match_at(text, start, s).is_some();
            } else {
                match find(text, pos, s) {
                    Some((_, e)) => pos = e,
                    None => return false,
                }
            }
        }
        true
    }
}

/// The end of `s` matched at byte `start`.
fn match_at(text: &str, start: usize, s: &Seg) -> Option<usize> {
    let mut it = text[start..].char_indices();
    let mut end = start;
    for pc in &s.chars {
        let (i, c) = it.next()?;
        if let Pc::Lit(l) = pc {
            if *l != c {
                return None;
            }
        }
        end = start + i + c.len_utf8();
    }
    Some(end)
}

/// The leftmost match of `s` at or after byte `from`.
fn find(text: &str, from: usize, s: &Seg) -> Option<(usize, usize)> {
    if let Some(l) = &s.lit {
        return text[from..]
            .find(l.as_str())
            .map(|i| (from + i, from + i + l.len()));
    }
    let need = s.chars.len();
    let mut left = text[from..].chars().count();
    for (i, _) in text[from..].char_indices() {
        if left < need {
            break;
        }
        if let Some(e) = match_at(text, from + i, s) {
            return Some((from + i, e));
        }
        left -= 1;
    }
    None
}

#[derive(Debug, Clone, Copy)]
enum Where {
    Path,
    Name,
    Folder,
}

/// Values from `lo` (included) up to `hi` (not included).
#[derive(Debug, Clone, Copy)]
struct Range {
    lo: Option<i64>,
    hi: Option<i64>,
}

impl Range {
    fn has(&self, v: i64) -> bool {
        self.lo.is_none_or(|l| v >= l) && self.hi.is_none_or(|h| v < h)
    }
}

#[derive(Debug, Clone)]
enum Term {
    All,
    Text(Where, Pat),
    Ext(Vec<Pat>),
    When(Range),
    Size(Range),
}

#[derive(Debug, Clone)]
enum Node {
    Term(Term),
    Not(Box<Node>),
    And(Vec<Node>),
    Or(Vec<Node>),
}

impl Node {
    fn eval(&self, r: &Row) -> bool {
        match self {
            Node::Term(t) => match t {
                Term::All => true,
                Term::Text(w, p) => p.is_match(match w {
                    Where::Path => r.path,
                    Where::Name => r.name,
                    Where::Folder => r.folder,
                }),
                Term::Ext(ps) => ps.iter().any(|p| p.is_match(r.ext)),
                Term::When(g) => r.when.is_some_and(|v| g.has(v)),
                Term::Size(g) => r.size.is_some_and(|v| g.has(v.min(i64::MAX as u64) as i64)),
            },
            Node::Not(n) => !n.eval(r),
            Node::And(v) => v.iter().all(|n| n.eval(r)),
            Node::Or(v) => v.iter().any(|n| n.eval(r)),
        }
    }
}

/// A parsed search.
#[derive(Debug, Clone)]
pub struct Query {
    node: Option<Node>,
    hint: Option<String>,
}

impl Query {
    pub fn parse(text: &str, opts: &Options) -> Query {
        let text: String = text.chars().take(MAX_CHARS).collect();
        if text.trim().is_empty() {
            return Query {
                node: None,
                hint: None,
            };
        }
        match try_parse(&text, opts) {
            Ok(node) => Query {
                node: Some(node),
                hint: None,
            },
            Err(msg) => Query {
                node: Some(Node::And(
                    text.split_whitespace()
                        .map(|w| Node::Term(Term::Text(Where::Path, Pat::compile(w, false, false))))
                        .collect(),
                )),
                hint: Some(format!("{msg}, searching as plain words")),
            },
        }
    }

    /// Nothing was typed: everything matches.
    pub fn is_empty(&self) -> bool {
        self.node.is_none()
    }

    /// A one-line note when the text could not be read as a search.
    pub fn hint(&self) -> Option<&str> {
        self.hint.as_deref()
    }

    pub fn matches(&self, row: &Row) -> bool {
        self.node.as_ref().is_none_or(|n| n.eval(row))
    }
}

#[derive(Debug)]
enum Tok {
    L,
    R,
    Bar,
    Word(String),
    Phrase {
        neg: bool,
        field: Option<String>,
        text: String,
    },
}

fn trunc(s: &str) -> String {
    if s.chars().count() > 40 {
        let mut t: String = s.chars().take(40).collect();
        t.push_str("...");
        t
    } else {
        s.to_string()
    }
}

/// `name:` of a field, when `s` is `letters:` (two or more, so `C:` is a drive).
fn field_name(s: &str) -> Option<&str> {
    let n = s.strip_suffix(':')?;
    (n.len() >= 2 && n.chars().all(|c| c.is_ascii_alphabetic())).then_some(n)
}

/// What stands just before a quote: nothing, `-`, `field:` or `-field:`.
fn quote_prefix(cur: &str) -> Option<(bool, Option<String>)> {
    if cur.is_empty() {
        return Some((false, None));
    }
    if cur == "-" {
        return Some((true, None));
    }
    let (neg, rest) = match cur.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, cur),
    };
    field_name(rest).map(|n| (neg, Some(n.to_lowercase())))
}

fn tokenize(text: &str) -> Result<Vec<Tok>, String> {
    let cs: Vec<char> = text.chars().collect();
    let mut toks = Vec::new();
    let mut cur = String::new();
    let mut i = 0;
    fn flush(cur: &mut String, toks: &mut Vec<Tok>) {
        if !cur.is_empty() {
            toks.push(Tok::Word(std::mem::take(cur)));
        }
    }
    while i < cs.len() {
        let c = cs[i];
        match c {
            '(' => {
                // `-(a OR b)` negates the group, like `NOT (a OR b)`.
                if cur == "-" {
                    cur = "NOT".into();
                }
                flush(&mut cur, &mut toks);
                toks.push(Tok::L);
            }
            ')' => {
                flush(&mut cur, &mut toks);
                toks.push(Tok::R);
            }
            '|' => {
                flush(&mut cur, &mut toks);
                toks.push(Tok::Bar);
            }
            '"' => {
                let Some(len) = cs[i + 1..].iter().position(|&x| x == '"') else {
                    return Err("Unclosed quote".into());
                };
                let body: String = cs[i + 1..i + 1 + len].iter().collect();
                let (neg, field) = match quote_prefix(&cur) {
                    Some(p) => {
                        cur.clear();
                        p
                    }
                    None => {
                        flush(&mut cur, &mut toks);
                        (false, None)
                    }
                };
                toks.push(Tok::Phrase {
                    neg,
                    field,
                    text: body,
                });
                i += len + 1;
            }
            c if c.is_whitespace() => flush(&mut cur, &mut toks),
            c => cur.push(c),
        }
        i += 1;
    }
    flush(&mut cur, &mut toks);
    Ok(toks)
}

#[derive(Clone, Copy, PartialEq)]
enum Op {
    None,
    Gt,
    Ge,
    Lt,
    Le,
    Eq,
}

fn split_op(v: &str) -> (Op, &str) {
    for (p, op) in [
        (">=", Op::Ge),
        ("<=", Op::Le),
        (">", Op::Gt),
        ("<", Op::Lt),
        ("=", Op::Eq),
    ] {
        if let Some(r) = v.strip_prefix(p) {
            return (op, r);
        }
    }
    (Op::None, v)
}

fn civil_days(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * ((m + 9) % 12) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn month_len(y: i64, m: i64) -> i64 {
    match m {
        2 if (y % 4 == 0 && y % 100 != 0) || y % 400 == 0 => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

fn digits(s: &str) -> Option<i64> {
    (!s.is_empty() && s.len() <= 4 && s.bytes().all(|b| b.is_ascii_digit()))
        .then(|| s.parse().ok())
        .flatten()
}

/// `2026-12-01` or `12/1/2026` (month first) as (year, month, day).
fn ymd(s: &str) -> Option<(i64, i64, i64)> {
    let (y, m, d) = if s.contains('-') {
        let p: Vec<&str> = s.split('-').collect();
        let [y, m, d] = p[..] else { return None };
        if y.len() != 4 {
            return None;
        }
        (digits(y)?, digits(m)?, digits(d)?)
    } else {
        let p: Vec<&str> = s.split('/').collect();
        let [m, d, y] = p[..] else { return None };
        if y.len() != 4 {
            return None;
        }
        (digits(y)?, digits(m)?, digits(d)?)
    };
    ((1900..=2999).contains(&y) && (1..=12).contains(&m) && d >= 1 && d <= month_len(y, m))
        .then_some((y, m, d))
}

fn date_term(value: &str, o: &Options) -> Result<Term, String> {
    if value.is_empty() {
        return Ok(Term::All);
    }
    let bad = || format!("Not a date: \"{}\"", trunc(value));
    let (op, rest) = split_op(value);
    let rel = rest.char_indices().last().and_then(|(i, u)| {
        let days = match u.to_ascii_lowercase() {
            'd' => 1,
            'w' => 7,
            'm' => 30,
            _ => return None,
        };
        let n = digits(&rest[..i])?;
        Some(n * days * DAY_MS)
    });
    let g = if let Some(back) = rel {
        let p = o.now_ms - back;
        match op {
            Op::None | Op::Eq | Op::Ge => Range {
                lo: Some(p),
                hi: None,
            },
            Op::Gt => Range {
                lo: Some(p + 1),
                hi: None,
            },
            Op::Lt => Range {
                lo: None,
                hi: Some(p),
            },
            Op::Le => Range {
                lo: None,
                hi: Some(p + 1),
            },
        }
    } else {
        let (y, m, d) = ymd(rest).ok_or_else(bad)?;
        let s = local_midnight(y, m, d, o);
        let e = local_midnight_next(y, m, d, o);
        match op {
            Op::None | Op::Eq => Range {
                lo: Some(s),
                hi: Some(e),
            },
            Op::Gt => Range {
                lo: Some(e),
                hi: None,
            },
            Op::Ge => Range {
                lo: Some(s),
                hi: None,
            },
            Op::Lt => Range {
                lo: None,
                hi: Some(s),
            },
            Op::Le => Range {
                lo: None,
                hi: Some(e),
            },
        }
    };
    Ok(Term::When(g))
}

/// Local midnight of a date as ms since 1970. On Windows, when the caller is
/// in this machine's zone, the zone's own rules give each date its own
/// offset; otherwise one fixed offset is used.
fn local_midnight(y: i64, m: i64, d: i64, o: &Options) -> i64 {
    let wall = civil_days(y, m, d) * DAY_MS;
    #[cfg(windows)]
    if let Some(ms) = win_tz::to_utc(wall, o) {
        return ms;
    }
    wall - i64::from(o.tz_min) * 60_000
}

/// Local midnight of the day after a date.
fn local_midnight_next(y: i64, m: i64, d: i64, o: &Options) -> i64 {
    let wall = (civil_days(y, m, d) + 1) * DAY_MS;
    #[cfg(windows)]
    if let Some(ms) = win_tz::to_utc(wall, o) {
        return ms;
    }
    wall - i64::from(o.tz_min) * 60_000
}

#[cfg(windows)]
mod win_tz {
    use super::{civil_days, Options, DAY_MS};
    use windows_sys::Win32::Foundation::SYSTEMTIME;
    use windows_sys::Win32::System::Time::{
        SystemTimeToTzSpecificLocalTime, TzSpecificLocalTimeToSystemTime,
    };

    fn from_ms(ms: i64) -> Option<SYSTEMTIME> {
        let days = ms.div_euclid(DAY_MS);
        let rem = ms.rem_euclid(DAY_MS);
        // Days since 1970 to a civil date.
        let z = days + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z - era * 146_097;
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = doy - (153 * mp + 2) / 5 + 1;
        let m = if mp < 10 { mp + 3 } else { mp - 9 };
        let y = yoe + era * 400 + i64::from(m <= 2);
        if !(1601..=30_000).contains(&y) {
            return None;
        }
        Some(SYSTEMTIME {
            wYear: y as u16,
            wMonth: m as u16,
            wDayOfWeek: 0,
            wDay: d as u16,
            wHour: (rem / 3_600_000) as u16,
            wMinute: (rem / 60_000 % 60) as u16,
            wSecond: (rem / 1000 % 60) as u16,
            wMilliseconds: (rem % 1000) as u16,
        })
    }

    fn to_ms(t: &SYSTEMTIME) -> i64 {
        civil_days(i64::from(t.wYear), i64::from(t.wMonth), i64::from(t.wDay)) * DAY_MS
            + i64::from(t.wHour) * 3_600_000
            + i64::from(t.wMinute) * 60_000
            + i64::from(t.wSecond) * 1000
    }

    /// This machine's offset from UTC at an instant, in minutes.
    #[allow(unsafe_code)]
    pub fn offset_at(utc_ms: i64) -> Option<i32> {
        let u = from_ms(utc_ms)?;
        let mut l = u;
        // SAFETY: both pointers refer to live SYSTEMTIME values; null zone = current.
        if unsafe { SystemTimeToTzSpecificLocalTime(std::ptr::null(), &u, &mut l) } == 0 {
            return None;
        }
        i32::try_from((to_ms(&l) - to_ms(&u)) / 60_000).ok()
    }

    /// The UTC instant of a local wall time, only when the caller's offset is
    /// this machine's offset right now.
    #[allow(unsafe_code)]
    pub fn to_utc(wall_ms: i64, o: &Options) -> Option<i64> {
        if offset_at(o.now_ms)? != o.tz_min {
            return None;
        }
        let l = from_ms(wall_ms)?;
        let mut u = l;
        // SAFETY: as above.
        if unsafe { TzSpecificLocalTimeToSystemTime(std::ptr::null(), &l, &mut u) } == 0 {
            return None;
        }
        Some(to_ms(&u))
    }
}

fn size_term(value: &str) -> Result<Term, String> {
    if value.is_empty() {
        return Ok(Term::All);
    }
    let bad = || format!("Not a size: \"{}\"", trunc(value));
    let (op, rest) = split_op(value);
    let rest = rest.to_lowercase();
    let at = rest
        .find(|c: char| !(c.is_ascii_digit() || c == '.'))
        .unwrap_or(rest.len());
    let (num, unit) = rest.split_at(at);
    let mult = match unit {
        "" | "b" => 1.0,
        "kb" => 1024.0,
        "mb" => 1_048_576.0,
        "gb" => 1_073_741_824.0,
        _ => return Err(bad()),
    };
    if num.is_empty() || num.len() > 15 || num.matches('.').count() > 1 {
        return Err(bad());
    }
    let n = ((num.parse::<f64>().map_err(|_| bad())? * mult).round() as i64).min(1 << 60);
    let (lo, hi) = match op {
        Op::None | Op::Eq => (Some(n), Some(n + 1)),
        Op::Gt => (Some(n + 1), None),
        Op::Ge => (Some(n), None),
        Op::Lt => (None, Some(n)),
        Op::Le => (None, Some(n + 1)),
    };
    Ok(Term::Size(Range { lo, hi }))
}

fn field_term(name: &str, value: &str, quoted: bool, o: &Options) -> Result<Term, String> {
    let text = |w| {
        if value.is_empty() {
            Term::All
        } else {
            Term::Text(w, Pat::compile(value, !quoted, false))
        }
    };
    Ok(match name {
        "name" => text(Where::Name),
        "folder" => text(Where::Folder),
        "ext" => {
            let ps: Vec<Pat> = value
                .split(',')
                .map(|p| p.trim().trim_start_matches('.'))
                .filter(|p| !p.is_empty())
                .map(|p| Pat::compile(p, !quoted, true))
                .collect();
            if ps.is_empty() {
                Term::All
            } else {
                Term::Ext(ps)
            }
        }
        "opened" | "saved" => date_term(value, o)?,
        "size" if o.size_ok => size_term(value)?,
        "size" => return Err("size: works in Recovery files".into()),
        _ => return Err(format!("Unknown field \"{}:\"", trunc(name))),
    })
}

struct Parser<'a> {
    toks: Vec<Tok>,
    at: usize,
    terms: usize,
    o: &'a Options,
}

fn is_or(t: &Tok) -> bool {
    matches!(t, Tok::Bar) || matches!(t, Tok::Word(w) if w == "OR")
}
fn is_and(t: &Tok) -> bool {
    matches!(t, Tok::Word(w) if w == "AND")
}
fn is_not(t: &Tok) -> bool {
    matches!(t, Tok::Word(w) if w == "NOT")
}

impl Parser<'_> {
    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.at)
    }

    fn or(&mut self, depth: usize) -> Result<Node, String> {
        let mut parts = vec![self.and(depth)?];
        while self.peek().is_some_and(is_or) {
            self.at += 1;
            parts.push(self.and(depth)?);
        }
        Ok(if parts.len() == 1 {
            parts.remove(0)
        } else {
            Node::Or(parts)
        })
    }

    fn and(&mut self, depth: usize) -> Result<Node, String> {
        let mut parts = vec![self.unary(depth)?];
        loop {
            match self.peek() {
                None | Some(Tok::R) => break,
                Some(t) if is_or(t) => break,
                Some(t) if is_and(t) => self.at += 1,
                Some(_) => {}
            }
            parts.push(self.unary(depth)?);
        }
        Ok(if parts.len() == 1 {
            parts.remove(0)
        } else {
            Node::And(parts)
        })
    }

    fn unary(&mut self, depth: usize) -> Result<Node, String> {
        let mut neg = false;
        while self.peek().is_some_and(is_not) {
            self.at += 1;
            neg = !neg;
        }
        let node = match self.peek() {
            None => return Err("Missing a term at the end".into()),
            Some(Tok::R) => return Err("Missing a term before )".into()),
            Some(t) if is_or(t) || is_and(t) => return Err("Missing a term before OR/AND".into()),
            Some(Tok::L) => {
                if depth >= MAX_DEPTH {
                    return Err("Too many brackets inside brackets".into());
                }
                self.at += 1;
                let n = self.or(depth + 1)?;
                if !matches!(self.peek(), Some(Tok::R)) {
                    return Err("Missing )".into());
                }
                self.at += 1;
                n
            }
            Some(_) => {
                self.terms += 1;
                if self.terms > MAX_TERMS {
                    return Err(format!("Too many terms (most {MAX_TERMS})"));
                }
                let (n, t) = self.leaf()?;
                self.at += 1;
                if n {
                    neg = !neg;
                }
                Node::Term(t)
            }
        };
        Ok(if neg { Node::Not(Box::new(node)) } else { node })
    }

    /// The word or phrase at the cursor: whether it is negated with `-`, and the term.
    fn leaf(&self) -> Result<(bool, Term), String> {
        match &self.toks[self.at] {
            Tok::Phrase { neg, field, text } => Ok((
                *neg,
                match field {
                    Some(f) => field_term(f, text, true, self.o)?,
                    None => Term::Text(Where::Path, Pat::compile(text, false, false)),
                },
            )),
            Tok::Word(w) => {
                let (neg, rest) = match w.strip_prefix('-') {
                    Some(r) if !r.is_empty() => (true, r),
                    _ => (false, w.as_str()),
                };
                let term = match rest.split_once(':') {
                    Some((n, v)) if field_name(&format!("{n}:")).is_some() => {
                        field_term(&n.to_lowercase(), v, false, self.o)?
                    }
                    _ => Term::Text(Where::Path, Pat::compile(rest, true, false)),
                };
                Ok((neg, term))
            }
            _ => Err("Not a term".into()),
        }
    }
}

fn try_parse(text: &str, o: &Options) -> Result<Node, String> {
    let mut p = Parser {
        toks: tokenize(text)?,
        at: 0,
        terms: 0,
        o,
    };
    let n = p.or(0)?;
    if p.at < p.toks.len() {
        return Err("Unexpected )".into());
    }
    Ok(n)
}

#[cfg(test)]
#[path = "qsearch_tests.rs"]
mod tests;
