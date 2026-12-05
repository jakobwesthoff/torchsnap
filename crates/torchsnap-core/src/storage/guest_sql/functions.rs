// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// SQLite functions that stop at the statement's deadline
//
// SQLite computes `instr`, `replace`, the two-argument `trim`, `ltrim`
// and `rtrim`, `like` and `glob` in time that grows with the product of
// their arguments' lengths, and a call is one instruction that nothing
// interrupts: over values of 16 MiB one call runs for hours. A gadget's
// connection registers these ports of SQLite's C code in their place.
// They read their arguments with SQLite's own accessors, so a number or
// a blob turns into text exactly as in SQLite, and they follow the C code
// step by step, including where it reads a string up to its first NUL.
// What they add is a look at the statement's deadline, its abort flags
// and SQLite's interrupt after every stretch of work.
// =========================================================

use std::ffi::{CStr, c_int, c_void};
use std::sync::Arc;

use rusqlite::{Connection, ffi};

use super::super::sql_storage::{ClockSlot, StatementClock};

/// Units of work (bytes compared, characters stepped) between two looks at
/// the clock: a fraction of a millisecond.
const CHECK_EVERY: u64 = 1 << 20;

#[derive(Clone, Copy)]
enum Kind {
    Instr,
    Replace,
    /// `trim` with its sides: 1 left, 2 right, 3 both, as SQLite's flags.
    Trim(u8),
    Like,
    Glob,
}

struct Function {
    clock: Arc<ClockSlot>,
    kind: Kind,
}

/// Registers the replacements on `conn`, which must not run a statement
/// meanwhile.
pub(super) fn register(conn: &Connection, clock: &Arc<ClockSlot>) -> anyhow::Result<()> {
    let functions: [(&CStr, c_int, Kind); 8] = [
        (c"instr", 2, Kind::Instr),
        (c"replace", 3, Kind::Replace),
        (c"trim", 2, Kind::Trim(3)),
        (c"ltrim", 2, Kind::Trim(1)),
        (c"rtrim", 2, Kind::Trim(2)),
        (c"like", 2, Kind::Like),
        (c"like", 3, Kind::Like),
        (c"glob", 2, Kind::Glob),
    ];
    for (name, arguments, kind) in functions {
        let data = Box::into_raw(Box::new(Function {
            clock: Arc::clone(clock),
            kind,
        }));
        // SAFETY: the handle is the open connection's; SQLite owns `data`
        // from here and hands it to `destroy`, also when the call fails.
        let rc = unsafe {
            ffi::sqlite3_create_function_v2(
                conn.handle(),
                name.as_ptr(),
                arguments,
                ffi::SQLITE_UTF8 | ffi::SQLITE_DETERMINISTIC | ffi::SQLITE_INNOCUOUS,
                data.cast::<c_void>(),
                Some(call),
                None,
                None,
                Some(destroy),
            )
        };
        if rc != ffi::SQLITE_OK {
            anyhow::bail!("register {} ({rc})", name.to_string_lossy());
        }
    }
    Ok(())
}

unsafe extern "C" fn destroy(data: *mut c_void) {
    // SAFETY: `data` is the box `register` handed to SQLite.
    drop(unsafe { Box::from_raw(data.cast::<Function>()) });
}

unsafe extern "C" fn call(
    ctx: *mut ffi::sqlite3_context,
    argc: c_int,
    argv: *mut *mut ffi::sqlite3_value,
) {
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        // SAFETY: SQLite passes the data given at registration, and `argc`
        // values in `argv`.
        let (function, args) = unsafe {
            (
                &*ffi::sqlite3_user_data(ctx).cast::<Function>(),
                std::slice::from_raw_parts(argv, usize::try_from(argc).unwrap_or(0)),
            )
        };
        let mut work = Work {
            clock: function.clock.current(),
            // SAFETY: the context belongs to the running statement.
            db: unsafe { ffi::sqlite3_context_db_handle(ctx) },
            done: 0,
        };
        let answer = match function.kind {
            Kind::Instr => instr(args, &mut work),
            Kind::Replace => replace(args, &mut work),
            Kind::Trim(sides) => trim(args, sides, &mut work),
            Kind::Like => like(args, LIKE, &mut work),
            Kind::Glob => like(args, GLOB, &mut work),
        };
        // SAFETY: the context is the call's.
        unsafe { answer.deliver(ctx, &work) };
    }));
    if outcome.is_err() {
        // SAFETY: as above.
        unsafe {
            ffi::sqlite3_result_error(ctx, c"a SQL function failed in the host".as_ptr(), -1)
        };
    }
}

// =========================================================
// Answers and the clock
// =========================================================

enum Answer {
    Null,
    Integer(i64),
    Text(Vec<u8>),
    Error(&'static CStr),
    TooBig,
    NoMemory,
    Stopped,
}

impl Answer {
    /// SAFETY: `ctx` must be the context of the running call.
    unsafe fn deliver(self, ctx: *mut ffi::sqlite3_context, work: &Work) {
        // SAFETY: the caller's.
        unsafe {
            match self {
                Self::Null => ffi::sqlite3_result_null(ctx),
                Self::Integer(value) => ffi::sqlite3_result_int64(ctx, value),
                Self::Text(text) => ffi::sqlite3_result_text64(
                    ctx,
                    text.as_ptr().cast(),
                    text.len() as u64,
                    ffi::SQLITE_TRANSIENT(),
                    ffi::SQLITE_UTF8 as u8,
                ),
                Self::Error(message) => ffi::sqlite3_result_error(ctx, message.as_ptr(), -1),
                Self::TooBig => ffi::sqlite3_result_error_toobig(ctx),
                Self::NoMemory => ffi::sqlite3_result_error_nomem(ctx),
                Self::Stopped => {
                    if let Some(clock) = &work.clock {
                        clock.mark_interrupted();
                    }
                    ffi::sqlite3_result_error_code(ctx, ffi::SQLITE_INTERRUPT);
                }
            }
        }
    }
}

/// Work done in one call, and the bounds of the statement it belongs to.
struct Work {
    clock: Option<StatementClock>,
    db: *mut ffi::sqlite3,
    done: u64,
}

/// The statement ran out of time or was stopped from outside.
struct Stop;

impl Work {
    fn spend(&mut self, units: usize) -> Result<(), Stop> {
        self.done += units as u64;
        if self.done < CHECK_EVERY {
            return Ok(());
        }
        self.done = 0;
        let ran_out = self.clock.as_ref().is_some_and(StatementClock::ran_out);
        // SAFETY: the connection of the running statement.
        let interrupted = unsafe { ffi::sqlite3_is_interrupted(self.db) } != 0;
        if ran_out || interrupted {
            Err(Stop)
        } else {
            Ok(())
        }
    }

    fn limit(&self, limit: c_int) -> usize {
        // SAFETY: reads a limit of the running statement's connection.
        usize::try_from(unsafe { ffi::sqlite3_limit(self.db, limit, -1) }).unwrap_or(0)
    }
}

impl From<Stop> for Answer {
    fn from(_: Stop) -> Self {
        Answer::Stopped
    }
}

// =========================================================
// Reading values as SQLite's C code does
// =========================================================

/// The text of `value` as `sqlite3_value_text` gives it, `None` for NULL.
///
/// SAFETY: `value` must be an argument of the running call, and the slice
/// is valid until the value changes.
unsafe fn text<'a>(value: *mut ffi::sqlite3_value) -> Option<&'a [u8]> {
    // SAFETY: the caller's; text first, then its length, as SQLite asks.
    unsafe {
        let ptr = ffi::sqlite3_value_text(value);
        if ptr.is_null() {
            return None;
        }
        let len = usize::try_from(ffi::sqlite3_value_bytes(value)).unwrap_or(0);
        Some(std::slice::from_raw_parts(ptr, len))
    }
}

/// The byte at `i`, or the NUL SQLite's strings end with.
fn at(z: &[u8], i: usize) -> u8 {
    z.get(i).copied().unwrap_or(0)
}

/// `sqlite3Utf8Trans1`: the value bits of a UTF-8 lead byte.
const UTF8_TRANS1: [u8; 64] = [
    0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b, 0x0c, 0x0d, 0x0e, 0x0f,
    0x10, 0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x17, 0x18, 0x19, 0x1a, 0x1b, 0x1c, 0x1d, 0x1e, 0x1f,
    0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b, 0x0c, 0x0d, 0x0e, 0x0f,
    0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x00, 0x01, 0x02, 0x03, 0x00, 0x01, 0x00, 0x00,
];

/// `sqlite3Utf8Read`: the character at `*i`, which moves past it. Invalid
/// sequences read as U+FFFD, and the end reads as 0.
fn utf8_read(z: &[u8], i: &mut usize) -> u32 {
    let mut c = u32::from(at(z, *i));
    *i += 1;
    if c >= 0xc0 {
        c = u32::from(UTF8_TRANS1[(c - 0xc0) as usize]);
        while at(z, *i) & 0xc0 == 0x80 {
            c = (c << 6).wrapping_add(0x3f & u32::from(z[*i]));
            *i += 1;
        }
        if c < 0x80 || (c & 0xFFFF_F800) == 0xD800 || (c & 0xFFFF_FFFE) == 0xFFFE {
            c = 0xFFFD;
        }
    }
    c
}

/// `SQLITE_SKIP_UTF8`: moves `*i` past one character.
fn skip_utf8(z: &[u8], i: &mut usize) {
    let lead = at(z, *i);
    *i += 1;
    if lead >= 0xc0 {
        while at(z, *i) & 0xc0 == 0x80 {
            *i += 1;
        }
    }
}

// =========================================================
// instr(X, Y)
// =========================================================

/// SQLite's `instrFunc`.
fn instr(args: &[*mut ffi::sqlite3_value], work: &mut Work) -> Answer {
    let (haystack, needle) = (args[0], args[1]);
    // SAFETY: as above.
    let (type_haystack, type_needle) = unsafe {
        (
            ffi::sqlite3_value_type(haystack),
            ffi::sqlite3_value_type(needle),
        )
    };
    if type_haystack == ffi::SQLITE_NULL || type_needle == ffi::SQLITE_NULL {
        return Answer::Null;
    }
    // SAFETY: as above.
    if unsafe { ffi::sqlite3_value_bytes(needle) } <= 0 {
        return Answer::Integer(1);
    }
    let blobs = type_haystack == ffi::SQLITE_BLOB && type_needle == ffi::SQLITE_BLOB;
    let texts = type_haystack != ffi::SQLITE_BLOB && type_needle != ffi::SQLITE_BLOB;
    if blobs || texts {
        // SAFETY: as above; a blob's bytes are read as SQLite reads them.
        let (h, n) = unsafe {
            if blobs {
                (blob(haystack), blob(needle))
            } else {
                (text(haystack), text(needle))
            }
        };
        let (Some(h), Some(n)) = (h, n) else {
            return Answer::NoMemory;
        };
        return search(h, n, !blobs, work);
    }
    // One is a blob and the other is not: SQLite searches copies of both
    // turned into text.
    // SAFETY: copies of the call's arguments, freed below.
    unsafe {
        let (h, n) = (
            ffi::sqlite3_value_dup(haystack),
            ffi::sqlite3_value_dup(needle),
        );
        let answer = match (text(h), text(n)) {
            (Some(h), Some(n)) => search(h, n, true, work),
            _ => Answer::NoMemory,
        };
        ffi::sqlite3_value_free(h);
        ffi::sqlite3_value_free(n);
        answer
    }
}

/// The bytes of a blob, `None` when SQLite could not give them.
///
/// SAFETY: as for [`text`].
unsafe fn blob<'a>(value: *mut ffi::sqlite3_value) -> Option<&'a [u8]> {
    // SAFETY: the caller's.
    unsafe {
        let len = usize::try_from(ffi::sqlite3_value_bytes(value)).unwrap_or(0);
        let ptr = ffi::sqlite3_value_blob(value);
        if ptr.is_null() {
            return (len == 0).then_some(&[][..]);
        }
        Some(std::slice::from_raw_parts(ptr.cast::<u8>(), len))
    }
}

/// The position of `needle` in `haystack`, counted in characters for text
/// and bytes for blobs, from 1; 0 when it is not there.
fn search(haystack: &[u8], needle: &[u8], is_text: bool, work: &mut Work) -> Answer {
    let first = needle[0];
    let mut n: i64 = 1;
    let mut start = 0;
    let mut remaining = haystack.len();
    while needle.len() <= remaining
        && (haystack[start] != first || haystack[start..start + needle.len()] != *needle)
    {
        let compared = if haystack[start] == first {
            needle.len()
        } else {
            1
        };
        if let Err(stop) = work.spend(compared) {
            return stop.into();
        }
        n += 1;
        // Past one character of text, or one byte of a blob.
        loop {
            remaining -= 1;
            start += 1;
            if !(is_text && at(haystack, start) & 0xc0 == 0x80) {
                break;
            }
        }
    }
    if needle.len() > remaining {
        n = 0;
    }
    Answer::Integer(n)
}

// =========================================================
// replace(X, Y, Z)
// =========================================================

/// SQLite's `replaceFunc`.
fn replace(args: &[*mut ffi::sqlite3_value], work: &mut Work) -> Answer {
    // SAFETY: three arguments of the running call.
    let Some(string) = (unsafe { text(args[0]) }) else {
        return Answer::Null;
    };
    // SAFETY: as above.
    let Some(pattern) = (unsafe { text(args[1]) }) else {
        return Answer::Null;
    };
    if at(pattern, 0) == 0 {
        return Answer::Text(string.to_vec());
    }
    // SAFETY: as above.
    let Some(replacement) = (unsafe { text(args[2]) }) else {
        return Answer::Null;
    };
    let max_length = work.limit(ffi::SQLITE_LIMIT_LENGTH);
    let mut out = Vec::with_capacity(string.len());
    let mut i = 0;
    while i + pattern.len() <= string.len() {
        let matched = string[i] == pattern[0] && string[i..i + pattern.len()] == *pattern;
        let compared = if string[i] == pattern[0] {
            pattern.len()
        } else {
            1
        };
        if let Err(stop) = work.spend(compared) {
            return stop.into();
        }
        if matched {
            out.extend_from_slice(replacement);
            i += pattern.len();
        } else {
            out.push(string[i]);
            i += 1;
        }
        if replacement.len() > pattern.len() && out.len() + (string.len() - i) > max_length {
            return Answer::TooBig;
        }
    }
    out.extend_from_slice(&string[i..]);
    Answer::Text(out)
}

// =========================================================
// trim(X, Y), ltrim(X, Y), rtrim(X, Y)
// =========================================================

/// The characters of a trim set up to its first NUL, each as the bytes
/// `SQLITE_SKIP_UTF8` takes for it, in order.
fn set_chars(set: &[u8]) -> impl Iterator<Item = &[u8]> {
    let mut i = 0;
    std::iter::from_fn(move || {
        if at(set, i) == 0 {
            return None;
        }
        let start = i;
        skip_utf8(set, &mut i);
        Some(&set[start..i.min(set.len())])
    })
}

/// SQLite's `trimFunc` with a character set. SQLite tries the set's
/// characters in order at each end and takes the first that fits; it
/// reads the set anew for each character it removes instead of keeping
/// an array of it.
fn trim(args: &[*mut ffi::sqlite3_value], sides: u8, work: &mut Work) -> Answer {
    // SAFETY: two arguments of the running call.
    if unsafe { ffi::sqlite3_value_type(args[0]) } == ffi::SQLITE_NULL {
        return Answer::Null;
    }
    // SAFETY: as above.
    let Some(input) = (unsafe { text(args[0]) }) else {
        return Answer::Null;
    };
    // SAFETY: as above.
    let Some(set) = (unsafe { text(args[1]) }) else {
        return Answer::Null;
    };
    let mut start = 0;
    let mut end = input.len();
    if at(set, 0) != 0 {
        if sides & 1 != 0 {
            while start < end {
                let rest = &input[start..end];
                let mut found = None;
                for char in set_chars(set) {
                    if let Err(stop) = work.spend(char.len()) {
                        return stop.into();
                    }
                    if char.len() <= rest.len() && rest[..char.len()] == *char {
                        found = Some(char.len());
                        break;
                    }
                }
                let Some(len) = found else { break };
                start += len;
            }
        }
        if sides & 2 != 0 {
            while start < end {
                let rest = &input[start..end];
                let mut found = None;
                for char in set_chars(set) {
                    if let Err(stop) = work.spend(char.len()) {
                        return stop.into();
                    }
                    if char.len() <= rest.len() && rest[rest.len() - char.len()..] == *char {
                        found = Some(char.len());
                        break;
                    }
                }
                let Some(len) = found else { break };
                end -= len;
            }
        }
    }
    Answer::Text(input[start..end].to_vec())
}

// =========================================================
// like(X, Y), like(X, Y, Z), glob(X, Y)
// =========================================================

#[derive(Clone, Copy)]
struct CompareInfo {
    match_all: u32,
    match_one: u32,
    match_set: u32,
    no_case: bool,
}

const GLOB: CompareInfo = CompareInfo {
    match_all: b'*' as u32,
    match_one: b'?' as u32,
    match_set: b'[' as u32,
    no_case: false,
};

const LIKE: CompareInfo = CompareInfo {
    match_all: b'%' as u32,
    match_one: b'_' as u32,
    match_set: 0,
    no_case: true,
};

/// SQLite's `likeFunc`: `like(pattern, string [, escape])`.
fn like(args: &[*mut ffi::sqlite3_value], info: CompareInfo, work: &mut Work) -> Answer {
    // SAFETY: the arguments of the running call.
    let pattern_bytes = unsafe { ffi::sqlite3_value_bytes(args[0]) };
    let max_pattern = work.limit(ffi::SQLITE_LIMIT_LIKE_PATTERN_LENGTH);
    if usize::try_from(pattern_bytes).unwrap_or(0) > max_pattern {
        return Answer::Error(c"LIKE or GLOB pattern too complex");
    }
    let mut info = info;
    let escape = if args.len() == 3 {
        // SAFETY: as above.
        let Some(escape) = (unsafe { text(args[2]) }) else {
            return Answer::Null;
        };
        let mut chars = 0;
        let mut i = 0;
        while at(escape, i) != 0 {
            skip_utf8(escape, &mut i);
            chars += 1;
        }
        if chars != 1 {
            return Answer::Error(c"ESCAPE expression must be a single character");
        }
        let escape = utf8_read(escape, &mut 0);
        if escape == info.match_all {
            info.match_all = 0;
        }
        if escape == info.match_one {
            info.match_one = 0;
        }
        escape
    } else {
        info.match_set
    };
    // SAFETY: as above.
    let (pattern, string) = unsafe { (text(args[0]), text(args[1])) };
    let (Some(pattern), Some(string)) = (pattern, string) else {
        return Answer::Null;
    };
    match pattern_compare(pattern, string, &info, escape, work) {
        Ok(Compared::Match) => Answer::Integer(1),
        Ok(_) => Answer::Integer(0),
        Err(stop) => stop.into(),
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Compared {
    Match,
    NoMatch,
    /// No match, and no later start for a wildcard can match either.
    NoWildcardMatch,
}

/// How the innermost wildcard looks for the next place to try the rest of
/// the pattern from.
#[derive(Clone, Copy)]
enum Scan {
    /// The next byte that is one of these (an ASCII character in either
    /// case); the rest of the pattern starts after it.
    Ascii([u8; 2]),
    /// The next character equal to this one.
    Char(u32),
    /// Every character; the rest of the pattern starts at the `[`.
    Class,
}

/// The innermost wildcard that may still try another place.
#[derive(Clone, Copy)]
struct Pending {
    scan: Scan,
    /// Where in the pattern the rest starts for each try.
    pattern: usize,
    /// Where in the string the scan goes on.
    string: usize,
}

/// SQLite's `patternCompare` without recursion. In SQLite a wildcard tries
/// the rest of the pattern at each place, recursively, and returns at once
/// whatever is not a plain "no match"; a nested wildcard that runs out of
/// string returns "no wildcard match", which every outer one passes on.
/// So only the innermost wildcard ever tries another place: on a plain
/// "no match" its scan goes on, and reaching a new wildcard replaces it.
fn pattern_compare(
    pattern: &[u8],
    string: &[u8],
    info: &CompareInfo,
    match_other: u32,
    work: &mut Work,
) -> Result<Compared, Stop> {
    let mut pending: Option<Pending> = None;
    let mut p = 0;
    let mut s = 0;
    loop {
        let attempt = compare_from(pattern, string, info, match_other, &mut p, &mut s, work)?;
        match attempt {
            Step::Done(result) => {
                if result != Compared::NoMatch {
                    return Ok(result);
                }
                // A plain "no match": the innermost wildcard tries its next
                // place.
                let Some(current) = pending.as_mut() else {
                    return Ok(Compared::NoMatch);
                };
                match next_place(current, pattern, string, work)? {
                    Some((next_p, next_s)) => {
                        p = next_p;
                        s = next_s;
                    }
                    None => return Ok(Compared::NoWildcardMatch),
                }
            }
            Step::Wildcard(mut wildcard) => match next_place(&mut wildcard, pattern, string, work)?
            {
                Some((next_p, next_s)) => {
                    pending = Some(wildcard);
                    p = next_p;
                    s = next_s;
                }
                None => return Ok(Compared::NoWildcardMatch),
            },
        }
    }
}

enum Step {
    Done(Compared),
    /// A wildcard was reached; it scans for the places to try the rest of
    /// the pattern from.
    Wildcard(Pending),
}

/// The next place `pending` tries, as positions in pattern and string, or
/// `None` when the string has no more.
fn next_place(
    pending: &mut Pending,
    _pattern: &[u8],
    string: &[u8],
    work: &mut Work,
) -> Result<Option<(usize, usize)>, Stop> {
    match pending.scan {
        Scan::Ascii(stops) => {
            // `strcspn` up to the string's NUL.
            let mut i = pending.string;
            loop {
                let byte = at(string, i);
                if byte == 0 {
                    work.spend(i - pending.string)?;
                    pending.string = i;
                    return Ok(None);
                }
                if byte == stops[0] || byte == stops[1] {
                    break;
                }
                i += 1;
            }
            work.spend(i + 1 - pending.string)?;
            pending.string = i + 1;
            Ok(Some((pending.pattern, i + 1)))
        }
        Scan::Char(c) => loop {
            let c2 = utf8_read(string, &mut pending.string);
            work.spend(1)?;
            if c2 == 0 {
                return Ok(None);
            }
            if c2 == c {
                return Ok(Some((pending.pattern, pending.string)));
            }
        },
        Scan::Class => {
            if at(string, pending.string) == 0 {
                return Ok(None);
            }
            let here = pending.string;
            skip_utf8(string, &mut pending.string);
            work.spend(1)?;
            Ok(Some((pending.pattern, here)))
        }
    }
}

/// One pass of `patternCompare` from `*p` and `*s`, up to its end or to a
/// wildcard.
fn compare_from(
    pattern: &[u8],
    string: &[u8],
    info: &CompareInfo,
    match_other: u32,
    p: &mut usize,
    s: &mut usize,
    work: &mut Work,
) -> Result<Step, Stop> {
    // One past the last escaped pattern character, where `_` is literal.
    let mut escaped: Option<usize> = None;
    loop {
        work.spend(1)?;
        let mut c = utf8_read(pattern, p);
        if c == 0 {
            let result = if at(string, *s) == 0 {
                Compared::Match
            } else {
                Compared::NoMatch
            };
            return Ok(Step::Done(result));
        }
        if c == info.match_all {
            // Further `*` and `?` right after it; each `?` takes one
            // character of the string.
            loop {
                c = utf8_read(pattern, p);
                if c == info.match_all {
                    continue;
                }
                if c == info.match_one && info.match_one != 0 {
                    if utf8_read(string, s) == 0 {
                        return Ok(Step::Done(Compared::NoWildcardMatch));
                    }
                    continue;
                }
                break;
            }
            if c == 0 {
                return Ok(Step::Done(Compared::Match));
            }
            if c == match_other {
                if info.match_set == 0 {
                    c = utf8_read(pattern, p);
                    if c == 0 {
                        return Ok(Step::Done(Compared::NoWildcardMatch));
                    }
                } else {
                    // `[...]` right after the wildcard: the class is tried
                    // at every character, starting with this one.
                    return Ok(Step::Wildcard(Pending {
                        scan: Scan::Class,
                        pattern: *p - 1,
                        string: *s,
                    }));
                }
            }
            let scan = if c < 0x80 {
                let c = c as u8;
                if info.no_case {
                    Scan::Ascii([c.to_ascii_uppercase(), c.to_ascii_lowercase()])
                } else {
                    Scan::Ascii([c, c])
                }
            } else {
                Scan::Char(c)
            };
            return Ok(Step::Wildcard(Pending {
                scan,
                pattern: *p,
                string: *s,
            }));
        }
        if c == match_other {
            if info.match_set == 0 {
                c = utf8_read(pattern, p);
                if c == 0 {
                    return Ok(Step::Done(Compared::NoMatch));
                }
                escaped = Some(*p);
            } else {
                let mut prior_c = 0;
                let mut seen = false;
                let mut invert = false;
                let c = utf8_read(string, s);
                if c == 0 {
                    return Ok(Step::Done(Compared::NoMatch));
                }
                let mut c2 = utf8_read(pattern, p);
                if c2 == u32::from(b'^') {
                    invert = true;
                    c2 = utf8_read(pattern, p);
                }
                if c2 == u32::from(b']') {
                    if c == u32::from(b']') {
                        seen = true;
                    }
                    c2 = utf8_read(pattern, p);
                }
                while c2 != 0 && c2 != u32::from(b']') {
                    work.spend(1)?;
                    if c2 == u32::from(b'-')
                        && at(pattern, *p) != b']'
                        && at(pattern, *p) != 0
                        && prior_c > 0
                    {
                        c2 = utf8_read(pattern, p);
                        if c >= prior_c && c <= c2 {
                            seen = true;
                        }
                        prior_c = 0;
                    } else {
                        if c == c2 {
                            seen = true;
                        }
                        prior_c = c2;
                    }
                    c2 = utf8_read(pattern, p);
                }
                if c2 == 0 || seen == invert {
                    return Ok(Step::Done(Compared::NoMatch));
                }
                continue;
            }
        }
        let c2 = utf8_read(string, s);
        if c == c2 {
            continue;
        }
        if info.no_case && c < 0x80 && c2 < 0x80 && (c as u8).eq_ignore_ascii_case(&(c2 as u8)) {
            continue;
        }
        if c == info.match_one && escaped != Some(*p) && c2 != 0 {
            continue;
        }
        return Ok(Step::Done(Compared::NoMatch));
    }
}

#[cfg(test)]
mod tests;
