//! A JSON string's body decoded a piece at a time, for a literal never
//! held whole (SEC-05). It takes what `serde_json` takes: no control
//! character, the eight short escapes, `\uXXXX`, and a surrogate only in
//! its pair.

/// What [`StringDecoder::feed`] found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fed {
    /// Every byte fed belongs to the string, which has not closed.
    More,
    /// The closing quote, after this many of the bytes fed, it among
    /// them.
    Closed(usize),
    /// No JSON string: an escape, a control character or a surrogate
    /// JSON refuses.
    Invalid,
}

/// Where a [`StringDecoder`] is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum State {
    #[default]
    Plain,
    Escape,
    /// The hex digits read so far and their value.
    Unicode(u8, u32),
    /// A leading surrogate waits for `\`.
    Lead(u32),
    /// A leading surrogate and `\` wait for `u`.
    LeadEscape(u32),
    /// The trailing surrogate's hex digits read so far.
    Trail(u32, u8, u32),
}

/// Decodes the bytes after a string literal's opening quote.
#[derive(Debug, Clone, Default)]
pub struct StringDecoder {
    state: State,
}

impl StringDecoder {
    /// Takes the next `bytes`, appending what they decode to on `out`,
    /// which may end inside a character the next bytes complete.
    pub fn feed(&mut self, bytes: &[u8], out: &mut Vec<u8>) -> Fed {
        let mut at = 0;
        while at < bytes.len() {
            if self.state == State::Plain {
                let run = bytes[at..]
                    .iter()
                    .position(|&b| b == b'"' || b == b'\\' || b < 0x20)
                    .unwrap_or(bytes.len() - at);
                out.extend_from_slice(&bytes[at..at + run]);
                at += run;
                if at == bytes.len() {
                    break;
                }
                if bytes[at] == b'"' {
                    return Fed::Closed(at + 1);
                }
            }
            match self.step(bytes[at], out) {
                Some(next) => self.state = next,
                None => return Fed::Invalid,
            }
            at += 1;
        }

        Fed::More
    }

    /// The state past `byte`, which is no plain character of the
    /// string; none when JSON refuses it.
    fn step(&self, byte: u8, out: &mut Vec<u8>) -> Option<State> {
        match self.state {
            State::Plain => (byte == b'\\').then_some(State::Escape),
            State::Escape => escape(byte, out),
            State::Unicode(n, value) => {
                let value = value * 16 + char::from(byte).to_digit(16)?;
                if n < 3 {
                    return Some(State::Unicode(n + 1, value));
                }
                unit(value, out)
            }
            State::Lead(high) => (byte == b'\\').then_some(State::LeadEscape(high)),
            State::LeadEscape(high) => (byte == b'u').then_some(State::Trail(high, 0, 0)),
            State::Trail(high, n, value) => {
                let value = value * 16 + char::from(byte).to_digit(16)?;
                if n < 3 {
                    return Some(State::Trail(high, n + 1, value));
                }
                if !(0xdc00..0xe000).contains(&value) {
                    return None;
                }
                push(0x10000 + ((high - 0xd800) << 10) + (value - 0xdc00), out)
            }
        }
    }
}

/// The state past the byte after a `\`.
fn escape(byte: u8, out: &mut Vec<u8>) -> Option<State> {
    let c = match byte {
        b'"' | b'\\' | b'/' => byte,
        b'b' => 0x08,
        b'f' => 0x0c,
        b'n' => b'\n',
        b'r' => b'\r',
        b't' => b'\t',
        b'u' => return Some(State::Unicode(0, 0)),
        _ => return None,
    };
    out.push(c);

    Some(State::Plain)
}

/// The state past a `\uXXXX` of `value`.
fn unit(value: u32, out: &mut Vec<u8>) -> Option<State> {
    match value {
        0xd800..0xdc00 => Some(State::Lead(value)),
        _ => push(value, out),
    }
}

/// The character `value` written to `out`; none for a lone trailing
/// surrogate.
fn push(value: u32, out: &mut Vec<u8>) -> Option<State> {
    let c = char::from_u32(value)?;
    out.extend_from_slice(c.encode_utf8(&mut [0; 4]).as_bytes());

    Some(State::Plain)
}

#[cfg(test)]
mod tests;
