//! One pass over encoded bytes, before any of them is decoded: what a
//! schema cannot refuse, or serde would read in silence. It keeps its
//! own stack, so no input nests deep enough to overflow the thread's.

use super::{Error, MAX_BYTES, MAX_DEPTH, MAX_SAFE};

/// One value's marker and the bytes that belong to it alone.
enum Item<'a> {
    /// A value that holds no other and is no map key.
    Scalar,
    Text(&'a str),
    /// An array of this many values.
    Array(u64),
    /// A map of this many pairs.
    Map(u64),
}

/// An array or map still being read.
struct Open<'a> {
    /// The values it has yet to hold, a map's keys counted.
    left: u64,
    is_map: bool,
    last_key: Option<&'a str>,
}

impl<'a> Open<'a> {
    /// Takes `item` as the next value, holding a map's keys to text in
    /// strictly ascending byte order.
    fn accept(&mut self, item: &Item<'a>) -> Result<(), Error> {
        if self.is_map && self.left.is_multiple_of(2) {
            let Item::Text(key) = *item else {
                return Err(Error::NonTextKey);
            };
            match self.last_key.replace(key) {
                Some(last) if last == key => return Err(Error::DuplicateKey),
                Some(last) if last > key => return Err(Error::UnsortedKeys),
                _ => {}
            }
        }
        self.left -= 1;

        Ok(())
    }
}

/// Holds `bytes` to one value within the limits.
pub(super) fn check(bytes: &[u8]) -> Result<(), Error> {
    if bytes.len() > MAX_BYTES {
        return Err(Error::TooLarge(bytes.len()));
    }
    let mut input = Input(bytes);
    let mut open: Vec<Open> = Vec::new();
    loop {
        let item = input.item()?;
        if let Some(top) = open.last_mut() {
            top.accept(&item)?;
        }
        match item {
            Item::Array(n) => enter(&mut open, n, false)?,
            Item::Map(n) => enter(&mut open, 2 * n, true)?,
            Item::Scalar | Item::Text(_) => {}
        }
        while open.last().is_some_and(|o| o.left == 0) {
            open.pop();
        }
        if open.is_empty() {
            break;
        }
    }

    if input.0.is_empty() {
        Ok(())
    } else {
        Err(Error::Trailing)
    }
}

fn enter(open: &mut Vec<Open<'_>>, left: u64, is_map: bool) -> Result<(), Error> {
    if open.len() == MAX_DEPTH {
        return Err(Error::TooDeep);
    }
    open.push(Open {
        left,
        is_map,
        last_key: None,
    });

    Ok(())
}

/// The bytes not yet read.
struct Input<'a>(&'a [u8]);

impl<'a> Input<'a> {
    fn take(&mut self, n: u64) -> Result<&'a [u8], Error> {
        let n = usize::try_from(n).map_err(|_| Error::Truncated)?;
        let (taken, rest) = self.0.split_at_checked(n).ok_or(Error::Truncated)?;
        self.0 = rest;

        Ok(taken)
    }

    /// The next `width` bytes as a big-endian number, `width` at most 8.
    fn number(&mut self, width: u64) -> Result<u64, Error> {
        let taken = self.take(width)?;

        Ok(taken.iter().fold(0, |n, &b| n << 8 | u64::from(b)))
    }

    fn item(&mut self) -> Result<Item<'a>, Error> {
        let marker = self.take(1)?[0];
        match marker {
            0x00..=0x7f | 0xc0 | 0xc2 | 0xc3 | 0xe0..=0xff => Ok(Item::Scalar),
            0x80..=0x8f => Ok(Item::Map(u64::from(marker & 0x0f))),
            0x90..=0x9f => Ok(Item::Array(u64::from(marker & 0x0f))),
            0xa0..=0xbf => self.text(u64::from(marker & 0x1f)),
            0xc1 => Err(Error::Reserved),
            0xc4..=0xc6 => self.binary(1 << (marker - 0xc4)),
            0xc7..=0xc9 | 0xd4..=0xd8 => Err(Error::Extension),
            0xca | 0xcb => Err(Error::Float),
            0xcc..=0xcf => self.unsigned(1 << (marker - 0xcc)),
            0xd0..=0xd3 => self.signed(1 << (marker - 0xd0)),
            0xd9..=0xdb => {
                let len = self.number(1 << (marker - 0xd9))?;
                self.text(len)
            }
            0xdc | 0xdd => Ok(Item::Array(self.number(2 << (marker - 0xdc))?)),
            0xde | 0xdf => Ok(Item::Map(self.number(2 << (marker - 0xde))?)),
        }
    }

    fn text(&mut self, len: u64) -> Result<Item<'a>, Error> {
        let taken = self.take(len)?;

        std::str::from_utf8(taken)
            .map(Item::Text)
            .map_err(Error::Utf8)
    }

    fn binary(&mut self, width: u64) -> Result<Item<'a>, Error> {
        let len = self.number(width)?;
        self.take(len)?;

        Ok(Item::Scalar)
    }

    fn unsigned(&mut self, width: u64) -> Result<Item<'a>, Error> {
        safe(i128::from(self.number(width)?))
    }

    fn signed(&mut self, width: u64) -> Result<Item<'a>, Error> {
        // Sign-extend from the width read.
        let shift = 64 - 8 * width;
        let extended = (self.number(width)? << shift).cast_signed() >> shift;

        safe(i128::from(extended))
    }
}

fn safe<'a>(n: i128) -> Result<Item<'a>, Error> {
    if n.unsigned_abs() > u128::from(MAX_SAFE) {
        return Err(Error::Integer(n));
    }

    Ok(Item::Scalar)
}
