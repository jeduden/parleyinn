//! The redacted line a recorded event holds, read again to compare it
//! with a line (REC-04, REC-07): whole, or, past what a window holds, as
//! its [`Skeleton`] (SEC-05).

use std::io::{self, BufReader, Read};

use record::id::Address;
use redaction::json_string::{Fed, StringDecoder};
use serde_json::Value;
use store::{HeldContent, StoreError};

use crate::skeleton::{READ, Skeleton, comparable};

/// The redacted line an event holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Text {
    pub(crate) text: String,
    /// Whether `text` is what a long line is compared by.
    pub(crate) skeletal: bool,
}

impl Text {
    /// What it is compared by.
    pub(crate) fn comparable(self) -> Result<String, StoreError> {
        if self.skeletal {
            return Ok(self.text);
        }

        of(&mut self.text.as_bytes()).map_err(StoreError::Io)
    }
}

/// What a text read from `source` is compared by.
fn of(source: &mut dyn Read) -> io::Result<String> {
    Ok(comparable(&Skeleton::read(source)?))
}

/// The line the event at `address` holds in `content`, whole when its
/// encoding is at most `longest` bytes; none where a purge erased it.
///
/// # Errors
///
/// Fails when the payload cannot be read or the content does not parse.
pub(crate) fn text(
    address: Address,
    content: HeldContent,
    longest: usize,
) -> Result<Option<Text>, StoreError> {
    let failed = |source| StoreError::Payload { address, source };
    let encoded = match content {
        HeldContent::Erased => return Ok(None),
        HeldContent::Inline(encoded) => encoded,
        HeldContent::Payload { size, bytes } if size > longest as u64 => {
            let text = of(&mut Member::of(bytes).map_err(failed)?).map_err(failed)?;
            return Ok(Some(Text {
                text,
                skeletal: true,
            }));
        }
        HeldContent::Payload { mut bytes, .. } => {
            let mut encoded = String::new();
            bytes.read_to_string(&mut encoded).map_err(failed)?;
            encoded
        }
    };
    let corrupt = |what: String| StoreError::Corrupt {
        address: Some(address),
        what,
    };
    let content: Value =
        serde_json::from_str(&encoded).map_err(|e| corrupt(format!("content: {e}")))?;
    let text = content["text"]
        .as_str()
        .ok_or_else(|| corrupt("content: no text".to_owned()))?
        .to_owned();

    Ok(Some(Text {
        text,
        skeletal: false,
    }))
}

/// What opens the text member of a line's content.
const OPENS: &[u8] = br#""text":""#;

/// How many bytes of a content the text member opens within.
const OPENS_WITHIN: usize = 128;

/// The text of a line event's canonical content, decoded as it is read:
/// the content's last member, so what follows it only closes the
/// content, and one that does not parse so fails as it does held whole.
struct Member {
    source: BufReader<Box<dyn Read>>,
    decoder: StringDecoder,
    /// Decoded and not yet read.
    decoded: Vec<u8>,
    given: usize,
    closed: bool,
    /// What was read past the text's closing quote.
    after: Vec<u8>,
}

impl Member {
    fn of(source: Box<dyn Read>) -> io::Result<Self> {
        let mut source = BufReader::with_capacity(READ, source);
        let mut head = vec![0; OPENS_WITHIN];
        let mut held = 0;
        while held < head.len() {
            let n = source.read(&mut head[held..])?;
            if n == 0 {
                break;
            }
            held += n;
        }
        head.truncate(held);
        let at = head
            .windows(OPENS.len())
            .position(|w| w == OPENS)
            .ok_or_else(|| corrupt_content("no text"))?;
        let mut before = head[..at].to_vec();
        before.extend_from_slice(br#""text":""}"#);
        serde_json::from_slice::<Value>(&before).map_err(|_| corrupt_content("not JSON"))?;
        let mut member = Self {
            source,
            decoder: StringDecoder::default(),
            decoded: Vec::new(),
            given: 0,
            closed: false,
            after: Vec::new(),
        };
        member.decode(&head[at + OPENS.len()..])?;

        Ok(member)
    }

    fn decode(&mut self, bytes: &[u8]) -> io::Result<()> {
        match self.decoder.feed(bytes, &mut self.decoded) {
            Fed::More => Ok(()),
            Fed::Closed(n) => {
                self.closed = true;
                self.after
                    .extend_from_slice(bytes.get(n..).unwrap_or_default());
                Ok(())
            }
            Fed::Invalid => Err(corrupt_content("no string")),
        }
    }

    /// Refuses the content unless nothing but its close follows the text.
    fn ends(&mut self) -> io::Result<()> {
        let mut after = std::mem::take(&mut self.after);
        (&mut self.source).take(2).read_to_end(&mut after)?;
        if after != b"}" {
            return Err(corrupt_content("more after its text"));
        }
        self.after = after;

        Ok(())
    }
}

fn corrupt_content(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, format!("content: {what}"))
}

impl Read for Member {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        while self.given == self.decoded.len() && !self.closed {
            self.decoded.clear();
            self.given = 0;
            let mut read = [0; 4096];
            let n = self.source.read(&mut read)?;
            if n == 0 {
                return Err(io::Error::from(io::ErrorKind::UnexpectedEof));
            }
            self.decode(&read[..n])?;
        }
        if self.given == self.decoded.len() {
            self.ends()?;
        }
        let n = buf.len().min(self.decoded.len() - self.given);
        buf[..n].copy_from_slice(&self.decoded[self.given..self.given + n]);
        self.given += n;

        Ok(n)
    }
}

#[cfg(test)]
mod tests;
