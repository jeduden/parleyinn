//! Telling a planned check's `Bash` call by its command (REC-27,
//! ENG-42): the cheap filter a `PreToolUse` or `PostToolUse` hook
//! handler runs first, so a call that is no planned check's returns at once,
//! reading no worktree and recording nothing.
//!
//! It holds a command to the grammar of a planned check's command
//! exactly, as
//! `parinn result-receipt plan` builds it:
//!
//! ```text
//! SCRIPT --checks LIST --entry-digest DIGEST [--os-user USER] --program PROGRAM CHECK
//! ```
//!
//! one ASCII space between words, each word a [`plain_word`] and the
//! entry digest 64 lowercase hex digits. It is a filter, not the
//! decision: a call counts as a planned check's only when its command
//! equals exactly the command `plan` gives for an entry of the default
//! branch's list of checks, its entry digest included (REC-27). Every
//! command `plan` can give passes it. Nothing here reads a file, a
//! clock or randomness.

/// The most words a planned check's command holds: the one naming an OS user.
const WORDS: usize = 10;

/// What a `Bash` call's command names as its planned check: its entry
/// digest and its check's name, borrowed from the command. The call is a
/// planned check's only once its command equals what `plan` gives for
/// that entry (REC-27).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlannedCheck<'a> {
    /// The entry digest: 64 lowercase hex digits binding the check to
    /// its entry in the default branch's list of checks (ENG-42).
    pub entry_digest: &'a str,
    /// The check's name in the default branch's list of checks.
    pub name: &'a str,
}

impl<'a> PlannedCheck<'a> {
    /// The planned check `command` names, when it holds to the grammar of
    /// a planned check's command exactly; none for any other command, after
    /// reading at most its first eleven words.
    #[must_use]
    pub fn from_command(command: &'a str) -> Option<Self> {
        let mut words = [""; WORDS];
        let mut count = 0;
        for word in command.split(' ') {
            if count == WORDS || !plain_word(word) {
                return None;
            }
            words[count] = word;
            count += 1;
        }
        let (digest, name) = match &words[..count] {
            [
                _,
                "--checks",
                _,
                "--entry-digest",
                digest,
                "--program",
                _,
                name,
            ]
            | [
                _,
                "--checks",
                _,
                "--entry-digest",
                digest,
                "--os-user",
                _,
                "--program",
                _,
                name,
            ] => (*digest, *name),
            _ => return None,
        };

        entry_digest(digest).then_some(Self {
            entry_digest: digest,
            name,
        })
    }
}

/// Whether `word` reads the same to every shell, as each word of a
/// planned check's command must: not empty, and only ASCII letters, digits and
/// `-_./:+,@%`, so no white space, quote or shell metacharacter.
#[must_use]
pub fn plain_word(word: &str) -> bool {
    !word.is_empty()
        && word
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_./:+,@%".contains(&b))
}

/// Whether `word` is an entry digest as a planned check's command
/// spells it: 64 lowercase hex digits.
fn entry_digest(word: &str) -> bool {
    word.len() == 64 && word.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

#[cfg(test)]
mod tests;
