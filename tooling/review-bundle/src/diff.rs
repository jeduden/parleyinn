//! Reads a unified diff, as `git diff` prints it, for the paths it
//! changes, the lines it adds, and the requirement ids its changed lines
//! name.
//!
//! A `diff --git` header names its paths plainly (`a/X b/Y`) or, when a
//! path holds a quote, a control character or a byte past ASCII, as a
//! C-style quoted string (`"a/x\303\251"`). Both forms read. A header
//! that reads as neither is listed, never guessed at, so the analysis
//! can fail closed on it.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

/// The header every file's section of a diff starts with.
const HEADER: &str = "diff --git ";

/// What the diff's headers name.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Paths {
    /// Every path the diff changes, both sides of a rename, sorted and
    /// each once.
    pub paths: Vec<String>,
    /// Every header line whose paths do not read, in diff order.
    pub unparsed: Vec<String>,
}

/// Every path the `diff --git` headers of `diff` name, and the headers
/// that do not read.
#[must_use]
pub fn changed_paths(diff: &str) -> Paths {
    let mut paths = BTreeSet::new();
    let mut unparsed = Vec::new();
    for line in diff.lines().filter(|l| l.starts_with(HEADER)) {
        match header(line) {
            Some((a, b)) => {
                paths.insert(a);
                paths.insert(b);
            }
            None => unparsed.push(line.to_owned()),
        }
    }

    Paths {
        paths: paths.into_iter().collect(),
        unparsed,
    }
}

/// Every added line of `diff`, without its `+`, with the file it is
/// added to: the new side of the header above it, or the header line
/// itself when that does not read. Lines before any header belong to no
/// file and are left out.
#[must_use]
pub fn added_lines(diff: &str) -> Vec<(String, &str)> {
    signed_lines(diff, '+', "+++")
}

/// Every removed line of `diff`, without its `-`, with the file it is
/// removed from, named as [`added_lines`] names it.
#[must_use]
pub fn removed_lines(diff: &str) -> Vec<(String, &str)> {
    signed_lines(diff, '-', "---")
}

/// Every line of `diff` that starts with `sign`, without it, with its
/// file; a line that starts with `file_header` is no changed line.
fn signed_lines<'a>(diff: &'a str, sign: char, file_header: &str) -> Vec<(String, &'a str)> {
    let mut file: Option<String> = None;
    let mut out = Vec::new();
    for line in diff.lines() {
        if line.starts_with(HEADER) {
            file = Some(header(line).map_or_else(|| line.to_owned(), |(_, b)| b));
        } else if let (Some(changed), false, Some(f)) = (
            line.strip_prefix(sign),
            line.starts_with(file_header),
            &file,
        ) {
            out.push((f.clone(), changed));
        }
    }

    out
}

/// Each file's change in `diff`, by the new path of its header (or the
/// header line itself when its paths do not read): the lines it adds
/// and removes, a rename's `rename from` and `rename to` lines, a mode
/// change's `old mode` and `new mode` lines and a binary file's `index`
/// and `Binary files` or `GIT binary patch` lines, and nothing else. A
/// file's hunk places, context lines, similarity and index hashes of a
/// text file are left out, so the same change read against another merge
/// base reads the same.
#[must_use]
pub fn file_changes(diff: &str) -> BTreeMap<String, String> {
    let mut out: BTreeMap<String, String> = BTreeMap::new();
    let mut key: Option<String> = None;
    let mut index = String::new();
    let mut in_hunk = false;
    for line in diff.lines() {
        if line.starts_with(HEADER) {
            in_hunk = false;
            let name = header(line).map_or_else(|| line.to_owned(), |(_, b)| b);
            out.entry(name.clone()).or_default();
            key = Some(name);
            index.clear();
        } else if let Some(k) = &key {
            let text = out.entry(k.clone()).or_default();
            if line.starts_with("index ") {
                line.clone_into(&mut index);
            } else if line.starts_with("Binary files ") || line == "GIT binary patch" {
                let _ = writeln!(text, "{index}\n{line}");
            } else if line.starts_with("@@") {
                in_hunk = true;
            } else if changed_line(line, in_hunk) {
                let _ = writeln!(text, "{line}");
            }
        }
    }

    out
}

/// Whether `line` of a file's section is one `file_changes` keeps apart
/// from a binary file's. Before the first hunk, a `+++ ` or `--- `
/// line is the file's header; inside a hunk it is an added or removed
/// line whose text starts `++ ` or `-- `.
fn changed_line(line: &str, in_hunk: bool) -> bool {
    line.starts_with("rename from ")
        || line.starts_with("rename to ")
        || line.starts_with("old mode ")
        || line.starts_with("new mode ")
        || ((line.starts_with('+') || line.starts_with('-'))
            && (in_hunk || !(line.starts_with("+++ ") || line.starts_with("--- "))))
}

/// The old and new path a `diff --git` header names, or `None` when
/// either side does not read.
pub(crate) fn header(line: &str) -> Option<(String, String)> {
    let rest = line.strip_prefix(HEADER)?;
    let (a, rest) = if rest.starts_with('"') {
        let (a, rest) = quoted(rest)?;
        (a, rest.strip_prefix(' ')?)
    } else if rest.ends_with('"') {
        let at = rest.rfind(" \"")?;
        (rest[..at].to_owned(), &rest[at + 1..])
    } else {
        return plain(rest);
    };
    let b = if rest.starts_with('"') {
        let (b, tail) = quoted(rest)?;
        tail.is_empty().then_some(b)?
    } else {
        rest.to_owned()
    };

    Some((
        a.strip_prefix("a/")?.to_owned(),
        b.strip_prefix("b/")?.to_owned(),
    ))
}

/// The paths of an unquoted header's `rest`, `a/X b/Y`. A path may hold
/// ` b/` itself, so with more than one the split is ambiguous: it reads
/// only as the one split where both sides name the same path, as a
/// header of a file neither renamed nor copied does, and else not at
/// all.
fn plain(rest: &str) -> Option<(String, String)> {
    let splits: Vec<usize> = rest.match_indices(" b/").map(|(at, _)| at).collect();
    let at = match splits[..] {
        [at] => at,
        _ => *splits
            .iter()
            .find(|&&at| rest[..at].get(2..) == rest.get(at + 3..))?,
    };

    Some((
        rest[..at].strip_prefix("a/")?.to_owned(),
        rest[at + 3..].to_owned(),
    ))
}

/// The quoted string `s` starts with, unescaped, and what follows its
/// closing quote.
fn quoted(s: &str) -> Option<(String, &str)> {
    let body = s.strip_prefix('"')?;
    let mut escaped = false;
    let end = body.char_indices().find_map(|(i, c)| {
        let close = c == '"' && !escaped;
        escaped = c == '\\' && !escaped;
        close.then_some(i)
    })?;
    let bytes = unquote(&body[..end])?;

    Some((
        String::from_utf8_lossy(&bytes).into_owned(),
        &body[end + 1..],
    ))
}

/// The bytes the C-style escapes in `s` stand for: `\\`, `\"`, `\t`,
/// `\n`, `\r` and three octal digits. Any other escape does not read.
fn unquote(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len());
    let mut bytes = s.bytes();
    while let Some(b) = bytes.next() {
        if b != b'\\' {
            out.push(b);
            continue;
        }
        let byte = match bytes.next()? {
            b'\\' => b'\\',
            b'"' => b'"',
            b't' => b'\t',
            b'n' => b'\n',
            b'r' => b'\r',
            d @ b'0'..=b'7' => {
                let mut value = u32::from(d - b'0');
                for _ in 0..2 {
                    let d = bytes.next().filter(|d| (b'0'..=b'7').contains(d))?;
                    value = value * 8 + u32::from(d - b'0');
                }
                u8::try_from(value).ok()?
            }
            _ => return None,
        };
        out.push(byte);
    }

    Some(out)
}

/// Every requirement id `text` names, in order, repeats kept.
pub fn ids_in(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
        .filter(|t| srs::is_requirement_id(t))
}

/// Every requirement id an added or removed line names, sorted and each
/// once. File headers (`+++`, `---`) are not changed lines.
#[must_use]
pub fn mentioned_ids(diff: &str) -> Vec<String> {
    let changed = diff.lines().filter(|l| {
        (l.starts_with('+') || l.starts_with('-')) && !l.starts_with("+++") && !l.starts_with("---")
    });
    let out: BTreeSet<String> = changed
        .flat_map(|l| ids_in(&l[1..]))
        .map(str::to_owned)
        .collect();

    out.into_iter().collect()
}

/// Every requirement id an added or removed line of a file other than
/// Markdown or a test names, sorted and each once: code and
/// configuration that name a requirement, not prose that quotes one or a test
/// that takes one as its data. Lines before any header belong to no
/// file and are left out.
#[must_use]
pub fn ids_in_code(diff: &str) -> Vec<String> {
    let out: BTreeSet<String> = ids_by_file(diff)
        .into_iter()
        .filter(|(f, _)| !f.ends_with(".md") && !f.ends_with("/tests.rs") && !f.contains("/tests/"))
        .flat_map(|(_, ids)| ids)
        .collect();

    out.into_iter().collect()
}

/// Each file of `diff` whose added or removed lines name a requirement
/// id, with those ids: the new side of its header, or the header line
/// itself when that does not read. Lines before any header belong to no
/// file and are left out.
#[must_use]
pub fn ids_by_file(diff: &str) -> BTreeMap<String, BTreeSet<String>> {
    let mut file: Option<String> = None;
    let mut out: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for line in diff.lines() {
        if line.starts_with(HEADER) {
            file = Some(header(line).map_or_else(|| line.to_owned(), |(_, b)| b));
        } else if let Some(f) = &file
            && (line.starts_with('+') || line.starts_with('-'))
            && !line.starts_with("+++")
            && !line.starts_with("---")
        {
            let ids: Vec<String> = ids_in(&line[1..]).map(str::to_owned).collect();
            if !ids.is_empty() {
                out.entry(f.clone()).or_default().extend(ids);
            }
        }
    }

    out
}

/// The sections of `diff` for the files in `keep`, by either side of
/// their header, and every section whose header does not read, so a
/// file whose paths cannot be told is never left out. What precedes
/// the first header is left out.
#[must_use]
pub fn only(diff: &str, keep: &BTreeSet<String>) -> String {
    let mut out = String::new();
    let mut kept = false;
    for line in diff.split_inclusive('\n') {
        if line.starts_with(HEADER) {
            kept = header(line.trim_end_matches('\n'))
                .is_none_or(|(a, b)| keep.contains(&a) || keep.contains(&b));
        }
        if kept {
            out.push_str(line);
        }
    }

    out
}

/// One part of a diff split by file: the files it holds, in path
/// order, and their sections.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    /// Each file's path, the new side of its header, or the header
    /// line itself when that does not read.
    pub files: Vec<String>,
    pub text: String,
}

/// `diff` split into parts of at most `limit` bytes each, a file's
/// section never split: the sections sorted by path, so related files
/// stay together, and packed in that order, each part taking the next
/// section while it fits; a section larger than `limit` makes a part
/// alone. What precedes the first header leads the first part. An
/// empty diff has no part.
#[must_use]
pub fn split(diff: &str, limit: usize) -> Vec<Part> {
    let mut preamble = String::new();
    let mut sections: Vec<(String, String)> = Vec::new();
    for line in diff.split_inclusive('\n') {
        if line.starts_with(HEADER) {
            let header_line = line.trim_end_matches('\n');
            let path = header(header_line).map_or_else(|| header_line.to_owned(), |(_, b)| b);
            sections.push((path, String::new()));
        }
        match sections.last_mut() {
            Some((_, text)) => text.push_str(line),
            None => preamble.push_str(line),
        }
    }
    sections.sort_by(|a, b| a.0.cmp(&b.0));
    let mut parts: Vec<Part> = Vec::new();
    for (path, text) in sections {
        match parts.last_mut() {
            Some(part) if part.text.len() + text.len() <= limit => {
                part.files.push(path);
                part.text.push_str(&text);
            }
            _ => parts.push(Part {
                files: vec![path],
                text,
            }),
        }
    }
    match parts.first_mut() {
        Some(first) => first.text.insert_str(0, &preamble),
        None if !preamble.is_empty() => parts.push(Part {
            files: Vec::new(),
            text: preamble,
        }),
        None => {}
    }

    parts
}

/// Each file's section of `diff`, by its path, the new side of its
/// header or the header line itself when that does not read, in the
/// diff's order; what precedes the first header is left out.
#[must_use]
pub fn sections(diff: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for line in diff.split_inclusive('\n') {
        if line.starts_with(HEADER) {
            let header_line = line.trim_end_matches('\n');
            let path = header(header_line).map_or_else(|| header_line.to_owned(), |(_, b)| b);
            out.push((path, String::new()));
        }
        if let Some((_, text)) = out.last_mut() {
            text.push_str(line);
        }
    }

    out
}

/// The hunk of file `path` in `diff` that holds line `line` of the pull
/// request's file, its `@@` header and every line to the next: the hunk
/// whose lines on the pull request's side span it. A hunk that only
/// removes holds the line it was removed before. `None` for line 0, a
/// line no hunk holds and a file the diff does not change.
#[must_use]
pub fn hunk_at(diff: &str, path: &str, line: usize) -> Option<String> {
    let (_, section) = sections(diff).into_iter().find(|(p, _)| p == path)?;
    let mut found: Option<String> = None;
    for text in section.split_inclusive('\n') {
        if let Some((_, start, count)) = hunk(text) {
            if found.is_some() {
                break;
            }
            let held = line >= start && line < start + count.max(1);
            if held && line > 0 {
                found = Some(String::new());
            }
        }
        if let Some(hunk_text) = found.as_mut() {
            hunk_text.push_str(text);
        }
    }

    found
}

/// The width of the number [`numbered`] writes before a line.
const GUTTER: usize = 5;

/// `diff` with the line number each line has in the pull request's file
/// written before it: every added and context line of a hunk starts
/// with its number, a removed line with the same width left blank, so
/// a reader copies a finding's line and never counts it. A reader's
/// tool numbers the lines of the diff file itself, which are not the
/// file's. Headers, and what follows a hunk header that does not read,
/// stay as they are.
#[must_use]
pub fn numbered(diff: &str) -> String {
    let mut out = String::with_capacity(diff.len() + diff.len() / 4);
    // The lines of the hunk still to come, on main's side and on the
    // pull request's, and the number of the latter's next line.
    let (mut old, mut new, mut at) = (0usize, 0usize, 0usize);
    for line in diff.split_inclusive('\n') {
        if line.starts_with(HEADER) || (old == 0 && new == 0) {
            (old, at, new) = hunk(line).unwrap_or_default();
            out.push_str(line);
            continue;
        }
        match line.as_bytes().first() {
            Some(b'\\') => out.push_str(line),
            Some(b'-') => {
                old = old.saturating_sub(1);
                let _ = write!(out, "{:>GUTTER$} {line}", "");
            }
            first => {
                if first != Some(&b'+') {
                    old = old.saturating_sub(1);
                }
                new = new.saturating_sub(1);
                let _ = write!(out, "{at:>GUTTER$} {line}");
                at += 1;
            }
        }
    }

    out
}

/// What a hunk header, `@@ -a,b +c,d @@`, counts: the lines the hunk
/// holds of main's side, the number of the pull request's first, and the
/// lines it holds of the pull request's. A side with no count holds one
/// line. `None` for any other line.
fn hunk(line: &str) -> Option<(usize, usize, usize)> {
    let rest = line.strip_prefix("@@ -")?;
    let (old, rest) = rest.split_once(" +")?;
    let (new, _) = rest.split_once(" @@")?;
    let side = |s: &str| -> Option<(usize, usize)> {
        match s.split_once(',') {
            Some((start, count)) => Some((start.parse().ok()?, count.parse().ok()?)),
            None => Some((s.parse().ok()?, 1)),
        }
    };
    let ((_, old), (start, new)) = (side(old)?, side(new)?);

    Some((old, start, new))
}

#[cfg(test)]
mod tests;
