//! Reads the lines `strace -f -qq -xx -y` writes.

use std::collections::BTreeMap;

/// One line of a trace, unfinished calls joined to their ends.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    Call(Call),
    Exited { pid: u32, status: i32 },
    Killed { pid: u32, signal: String },
}

/// A system call that returned.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Call {
    pub pid: u32,
    pub name: String,
    /// The arguments as written, split at the top level.
    pub args: Vec<String>,
    /// What follows `= `.
    pub result: String,
}

impl Call {
    /// Whether the call did not fail.
    pub fn succeeded(&self) -> bool {
        !self.result.starts_with('-') && !self.result.starts_with('?')
    }

    /// The number the call returned.
    pub fn value(&self) -> Option<u32> {
        let digits: String = self
            .result
            .chars()
            .take_while(char::is_ascii_digit)
            .collect();
        digits.parse().ok()
    }
}

/// The text of a quoted `-xx` string argument, `"\x61\x62"`.
pub fn string(arg: &str) -> Option<String> {
    let inner = arg.strip_prefix('"')?.strip_suffix('"')?;
    decode(inner)
}

/// The path `-y` wrote after a descriptor, `3<\x2f>`.
pub fn annotation(arg: &str) -> Option<String> {
    let (_, rest) = arg.split_once('<')?;
    let (inner, _) = rest.split_once('>')?;
    decode(inner)
}

fn decode(hex: &str) -> Option<String> {
    if !hex.is_ascii() || !hex.len().is_multiple_of(4) {
        return None;
    }
    let bytes: Option<Vec<u8>> = hex
        .as_bytes()
        .chunks(4)
        .map(|chunk| {
            let digits = std::str::from_utf8(chunk.strip_prefix(b"\\x")?).ok()?;
            u8::from_str_radix(digits, 16).ok()
        })
        .collect();
    String::from_utf8(bytes?).ok()
}

/// Names a line by its process and call alone: its arguments may hold
/// what the check sent.
fn unreadable(line: &str) -> String {
    let (pid, rest) = line.split_once(' ').unwrap_or((line, ""));
    let pid: String = pid.chars().take_while(char::is_ascii_digit).collect();
    let call: String = rest
        .trim_start()
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
        .collect();
    format!("unreadable trace line of process {pid}: {call}")
}

/// Turns lines into events. Holds each unfinished call until its end.
#[derive(Debug, Default)]
pub struct Parser {
    unfinished: BTreeMap<u32, String>,
}

impl Parser {
    /// The event `line` completes, `None` for a line that completes
    /// none. A line it cannot read is an error.
    pub fn line(&mut self, line: &str) -> Result<Option<Event>, String> {
        let unreadable = || unreadable(line);
        let (pid, rest) = line.split_once(' ').ok_or_else(unreadable)?;
        let pid: u32 = pid.parse().map_err(|_| unreadable())?;
        let rest = rest.trim_start();
        if rest.starts_with("--- ") {
            return Ok(None);
        }
        if let Some(note) = rest.strip_prefix("+++ ") {
            return self.note(pid, note).ok_or_else(unreadable);
        }
        if let Some(start) = rest.strip_suffix("<unfinished ...>") {
            self.unfinished.insert(pid, start.to_owned());
            return Ok(None);
        }
        let whole = match rest.strip_prefix("<... ") {
            Some(resumed) => self.resume(pid, resumed).ok_or_else(unreadable)?,
            None => rest.to_owned(),
        };
        call(pid, &whole)
            .map(|c| Some(Event::Call(c)))
            .ok_or_else(unreadable)
    }

    fn resume(&mut self, pid: u32, resumed: &str) -> Option<String> {
        let (_, end) = resumed.split_once(" resumed>")?;
        let start = self.unfinished.remove(&pid)?;
        Some(format!("{start}{end}"))
    }

    fn note(&mut self, pid: u32, note: &str) -> Option<Option<Event>> {
        let note = note.strip_suffix(" +++")?;
        if let Some(status) = note.strip_prefix("exited with ") {
            let status = status.parse().ok()?;
            return Some(Some(Event::Exited { pid, status }));
        }
        if let Some(signal) = note.strip_prefix("killed by ") {
            let signal = signal.to_owned();
            return Some(Some(Event::Killed { pid, signal }));
        }
        // A thread that runs a new program takes its leader's pid, and
        // its unfinished call ends under that pid.
        let former = note.strip_prefix("superseded by execve in pid ")?;
        let start = self.unfinished.remove(&former.parse().ok()?)?;
        self.unfinished.insert(pid, start);
        Some(None)
    }
}

/// The length of `text` up to the first `stop` outside any bracket,
/// string or descriptor annotation.
fn top_level(text: &str, stop: u8) -> Option<usize> {
    let bytes = text.as_bytes();
    let (mut depth, mut i) = (0usize, 0);
    while i < bytes.len() {
        let byte = bytes[i];
        if depth == 0 && byte == stop {
            return Some(i);
        }
        match byte {
            b'"' => i += 1 + text[i + 1..].find('"')?,
            // Only a descriptor or AT_FDCWD is followed by `<`; the
            // `>` of `=>` closes nothing.
            b'<' if i > 0 && bytes[i - 1].is_ascii_alphanumeric() => i += text[i..].find('>')?,
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth = depth.checked_sub(1)?,
            _ => {}
        }
        i += 1;
    }
    None
}

fn call(pid: u32, text: &str) -> Option<Call> {
    let (name, mut rest) = text.split_once('(')?;
    let end = top_level(rest, b')')?;
    let result = rest[end + 1..].trim_start().strip_prefix("= ")?.to_owned();
    rest = &rest[..end];
    let mut args = Vec::new();
    while let Some(comma) = top_level(rest, b',') {
        args.push(rest[..comma].trim().to_owned());
        rest = &rest[comma + 1..];
    }
    args.push(rest.trim().to_owned());
    Some(Call {
        pid,
        name: name.to_owned(),
        args,
        result,
    })
}

#[cfg(test)]
mod tests;
