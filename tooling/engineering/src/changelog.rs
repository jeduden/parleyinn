//! One file per changelog entry. A pull request adds its entry as a
//! file of its own under [`DIR`], so two pull requests no longer edit
//! the same lines of [`CHANGELOG`]; a release joins the files into the
//! changelog.

use std::fs;
use std::io;

use crate::Checkout;
use crate::privacy::list_item;

/// The directory the entries not yet released are in.
pub const DIR: &str = "docs/changelog";

/// The released changelog.
pub const CHANGELOG: &str = "CHANGELOG.md";

/// The heading released sections are written below.
const UNRELEASED: &str = "## Unreleased";

/// What an entry's path and content look like, for a failure to say.
const SHAPE: &str = "docs/changelog/<YYMMDDHHMM>-<slug>.md (the UTC time now; \
                     the slug in a-z, 0-9 and -), with front matter `summary:`, \
                     a `# ` heading and `- ` bullets, each continuation line indented";

/// The entry files, newest first: each one's path and bullets; and what
/// is wrong with any that cannot be joined in full.
fn entries(c: &Checkout) -> (Vec<(String, String)>, Vec<String>) {
    let (mut read, mut problems) = (Vec::new(), Vec::new());
    let names = match names(c) {
        Ok(names) => names,
        Err(e) => return (read, vec![e]),
    };
    for name in names {
        let path = format!("{DIR}/{name}");
        if !well_named(&name) {
            problems.push(format!("{path}: an entry is named {SHAPE}"));
            continue;
        }
        match c.read_raw(&path).map(|body| bullets(&body)) {
            Err(e) => problems.push(e),
            Ok(Err(line)) => problems.push(format!(
                "{path}:{line}: is no `- ` bullet nor an indented line of one, \
                 so a release would drop it; an entry is {SHAPE}"
            )),
            Ok(Ok(text)) if text.is_empty() => {
                problems.push(format!("{path}: holds no `- ` bullet; an entry is {SHAPE}"));
            }
            Ok(Ok(text)) => read.push((path, text)),
        }
    }

    (read, problems)
}

/// The names in [`DIR`], newest first; none when there is no directory,
/// as after a release.
fn names(c: &Checkout) -> Result<Vec<String>, String> {
    let failed = |e: io::Error| format!("list {DIR}: {e}");
    let dir = match fs::read_dir(c.root.join(DIR)) {
        Ok(dir) => dir,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(failed(e)),
    };
    let mut names = dir
        .map(|e| e.map(|e| e.file_name().to_string_lossy().into_owned()))
        .collect::<Result<Vec<_>, _>>()
        .map_err(failed)?;
    names.sort_by(|a, b| b.cmp(a));

    Ok(names)
}

/// Whether `name` is `<YYMMDDHHMM>-<slug>.md`.
fn well_named(name: &str) -> bool {
    let Some((time, slug)) = name.strip_suffix(".md").and_then(|n| n.split_once('-')) else {
        return false;
    };
    let in_slug = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';

    time.len() == 10
        && time.chars().all(|c| c.is_ascii_digit())
        && !slug.is_empty()
        && slug.chars().all(in_slug)
}

/// The bullets of an entry file, after its front matter and heading, as
/// written; or the number of the first line that is part of none.
fn bullets(body: &str) -> Result<String, usize> {
    let lines: Vec<&str> = body.lines().collect();
    let mut at = 0;
    if lines.first() == Some(&"---") {
        at = lines
            .iter()
            .skip(1)
            .position(|l| *l == "---")
            .map_or(0, |end| end + 2);
    }
    let blank = |l: &&str| l.trim().is_empty();
    at += lines.iter().skip(at).take_while(|l| blank(l)).count();
    if lines.get(at).is_some_and(|l| l.starts_with("# ")) {
        at += 1;
    }
    let mut out: Vec<&str> = Vec::new();
    for (i, line) in lines.iter().enumerate().skip(at) {
        let continues = !out.is_empty() && (blank(line) || line.starts_with("  "));
        if line.starts_with("- ") || continues {
            out.push(line);
        } else if !blank(line) {
            return Err(i + 1);
        }
    }
    while out.last().is_some_and(blank) {
        out.pop();
    }

    Ok(out.iter().map(|l| format!("{l}\n")).collect())
}

/// The problems of [`CHANGELOG`]'s text: its unreleased section holds an
/// entry, or is not there.
fn unreleased(changelog: &str) -> Vec<String> {
    let mut lines = changelog.lines().enumerate();
    if !lines.any(|(_, l)| l.trim_end() == UNRELEASED) {
        return vec![format!("{CHANGELOG} has no `{UNRELEASED}` section")];
    }

    lines
        .take_while(|(_, l)| !l.starts_with("## "))
        .filter(|(_, l)| list_item(l))
        .take(1)
        .map(|(i, _)| {
            format!(
                "{CHANGELOG}:{}: `{UNRELEASED}` holds an entry; move it out of \
                 {CHANGELOG} into a file of its own, {SHAPE}",
                i + 1
            )
        })
        .collect()
}

/// What is wrong with where the unreleased entries are: none may sit in
/// [`CHANGELOG`], and each file under [`DIR`] must be one the join can
/// read in full.
#[must_use]
pub fn problems(c: &Checkout) -> Vec<String> {
    let mut out = c
        .read_raw(CHANGELOG)
        .map_or_else(|e| vec![e], |text| unreleased(&text));
    out.extend(entries(c).1);

    out
}

#[cfg(test)]
mod tests;
