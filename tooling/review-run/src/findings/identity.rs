//! A kept finding's identity across reviews of one pull request: its
//! path, the requirement ids and invariants it cites, sorted, and the
//! SHA-256 of its consequence normalised, never its line, which moves
//! with any edit. It is the identity `review-report`'s `identity`
//! module gives a finding of a generalist's answer, but for a dash
//! inside its sentence: that module ends the consequence there, and
//! this one reads on, because a stakeholder ruling settles the finding
//! this identity's handle names, and no other (ENG-37).

use review_bundle::dispatch::{DEEP_GENERALISTS, GENERALISTS, generalist_of};
use review_gate::Finding;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// How many hex digits a finding's handle has, 64 bits: short enough to
/// copy into a comment, and too many for an author to search for a file
/// name whose finding takes the handle of one already ruled on.
pub const HANDLE_LEN: usize = 16;

/// One finding's identity.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Fid {
    pub path: String,
    /// Its ids, sorted, each once.
    pub ids: Vec<String>,
    /// The SHA-256 of its normalised consequence, in hex.
    pub consequence: String,
}

impl Fid {
    /// The identity of a finding at `path` citing `ids`, its consequence
    /// `consequence`.
    #[must_use]
    pub fn new(path: &str, mut ids: Vec<String>, consequence: &str) -> Self {
        ids.sort();
        ids.dedup();
        let digest = Sha256::digest(normalise(consequence).as_bytes());
        Self {
            path: path.to_owned(),
            ids,
            consequence: digest.iter().map(|b| format!("{b:02x}")).collect(),
        }
    }

    /// Its handle, what a stakeholder ruling names it by (ENG-37): the
    /// first [`HANDLE_LEN`] hex digits of the SHA-256 of its path, ids
    /// and consequence, the same on every review that keeps it.
    #[must_use]
    pub fn handle(&self) -> String {
        let text = format!(
            "{}\n{}\n{}",
            self.path,
            self.ids.join(","),
            self.consequence
        );
        let mut hex: String = Sha256::digest(text.as_bytes())
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        hex.truncate(HANDLE_LEN);
        hex
    }
}

/// `text` lowercased, its markup and closing punctuation dropped and
/// its whitespace collapsed, so a reworded space or a bold word is the
/// same consequence.
#[must_use]
pub fn normalise(text: &str) -> String {
    let words: Vec<String> = text
        .split_whitespace()
        .map(|w| w.trim_matches(['*', '_', '`']).to_lowercase())
        .filter(|w| !w.is_empty())
        .collect();
    words
        .join(" ")
        .trim_end_matches(['.', ';', ',', ':', '!'])
        .to_owned()
}

/// The ids in `text` shaped as a requirement id, `ENG-28`, or an
/// invariant, `I2`.
#[must_use]
pub fn ids(text: &str) -> Vec<String> {
    text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
        .filter(|w| id_shaped(w))
        .map(str::to_owned)
        .collect()
}

/// Whether `word` is shaped as a requirement id or an invariant.
fn id_shaped(word: &str) -> bool {
    let digits = |n: &str| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit());
    match word.split_once('-') {
        Some((family, n)) => {
            !family.is_empty() && family.bytes().all(|b| b.is_ascii_uppercase()) && digits(n)
        }
        None => word.strip_prefix('I').is_some_and(digits),
    }
}

/// The identity of a finding the review outcome kept: the sentence that
/// says what it breaks and every id its body cites.
#[must_use]
pub fn of_finding(f: &Finding) -> Fid {
    Fid::new(&f.path, ids(&f.body), sentence(&f.body))
}

/// `body` less its last part after a dash, when that part names the
/// finding's source. Every other part is the sentence's own: what
/// follows a dash may be all that tells two findings apart.
fn sentence(body: &str) -> &str {
    match body.rsplit_once(" — ") {
        Some((said, last)) if names_source(last) => said,
        _ => body,
    }
}

/// Whether `part` names a source: up to its first comma or bracket it is
/// an agent the review dispatches, or `mine`, markup aside. More agents
/// may follow a comma, and a generalist or the review itself may note in
/// brackets how the finding was kept. A part that names none stays in
/// the sentence, so no two findings share a handle for want of a source.
fn names_source(part: &str) -> bool {
    let name = part
        .split([',', '('])
        .next()
        .unwrap_or_default()
        .trim()
        .trim_matches(['*', '_', '`', '.'])
        .to_lowercase();
    let name = name.as_str();

    name == "mine"
        || GENERALISTS.contains(&name)
        || DEEP_GENERALISTS.contains(&name)
        || generalist_of(name).is_some()
}

#[cfg(test)]
mod tests;
