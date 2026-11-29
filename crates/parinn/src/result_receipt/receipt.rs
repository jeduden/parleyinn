//! The result receipt (ENG-42, ENG-44): a body the node's device key
//! signs under the result receipt's domain tag, parsed under a strict
//! schema within a size cap. The body's canonical encoding is what the
//! signature covers (ENG-42, ENG-44).

use std::fmt;

use std::collections::BTreeSet;

use key::KeyError;
use key::signing::{DeviceKey, PublicKey, Signature, SignatureKind, verify};
use record::digest::{Digest, HexError};
use record::id::Address;
use serde_json::{Map, Value, json};

/// The body's format version.
pub(crate) const FORMAT: u64 = 2;

/// The most bytes a receipt may hold (ENG-44).
pub(crate) const MAX_SIZE: usize = 1 << 20;

/// The evidence class of a result whose tree is unbound: the node's
/// word for it (LANE-05, ENG-42).
pub(crate) const CLAIM: &str = "claim";

/// What a result's tree reads when no worktree checkpoint binds it
/// (LANE-05).
pub(crate) const UNBOUND: &str = "unbound";

/// The evidence class a result needs to answer a check (LANE-05).
pub(crate) const OWN_CHECK: &str = "own check";

/// The classes ranked above `own check` (LANE-05).
pub(crate) const WITNESS_CHECK: &str = "witness check";
pub(crate) const CI_ATTESTED: &str = "CI attested";

/// One check's recorded result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Outcome {
    pub(crate) name: String,
    /// The digest of the check's entry in the list of checks.
    pub(crate) entry_digest: Digest,
    /// Its tool result's structural `is_error` is absent or false.
    pub(crate) passed: bool,
    /// The tree it was executed on; none while unbound.
    pub(crate) tree: Option<String>,
    pub(crate) evidence_class: String,
    pub(crate) origin: Origin,
    /// The address of the tool-result event its capture came from.
    pub(crate) capture: Address,
}

/// Whether a result ran for this receipt or was copied from the earlier
/// receipt it names (ENG-42).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Origin {
    Fresh,
    Reused,
}

impl Origin {
    fn as_str(self) -> &'static str {
        match self {
            Self::Fresh => "fresh",
            Self::Reused => "reused",
        }
    }

    fn parse(text: &str) -> Option<Self> {
        match text {
            "fresh" => Some(Self::Fresh),
            "reused" => Some(Self::Reused),
            _ => None,
        }
    }
}

/// Whether `value` is a Git object id: 40 or 64 lowercase hex digits.
pub(crate) fn object_id(value: &str) -> bool {
    matches!(value.len(), 40 | 64)
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// The review outcome as the review wrote it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Review {
    pub(crate) digest: Digest,
    pub(crate) content: String,
}

/// What a result receipt states.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Body {
    pub(crate) commit: String,
    pub(crate) tree: String,
    pub(crate) list_digest: Digest,
    pub(crate) results: Vec<Outcome>,
    pub(crate) review: Option<Review>,
    /// The digest of the reviewer definitions the review ran under.
    pub(crate) reviewer_definitions: Option<Digest>,
    /// The digest of the earlier receipt this one names.
    pub(crate) follows: Option<Digest>,
    /// The digest of the `parinn` executable that signed it.
    pub(crate) executable: Digest,
}

/// Why a receipt does not read.
#[derive(Debug)]
pub(crate) enum ReceiptError {
    Oversize {
        size: usize,
    },
    /// The bytes are not JSON.
    Json(serde_json::Error),
    /// A digest is not 64 lowercase hex digits.
    Hex {
        what: String,
        source: HexError,
    },
    /// A public key or a signature is not well formed.
    Key(KeyError),
    /// The schema refuses it.
    Malformed(String),
}

impl fmt::Display for ReceiptError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Oversize { size } => {
                write!(f, "receipt of {size} bytes is over the {MAX_SIZE} byte cap")
            }
            Self::Json(e) => write!(f, "malformed receipt: {e}"),
            Self::Hex { what, source } => write!(f, "malformed receipt: {what}: {source}"),
            Self::Key(e) => write!(f, "malformed receipt: {e}"),
            Self::Malformed(what) => write!(f, "malformed receipt: {what}"),
        }
    }
}

impl std::error::Error for ReceiptError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Json(e) => Some(e),
            Self::Hex { source, .. } => Some(source),
            Self::Key(e) => Some(e),
            Self::Oversize { .. } | Self::Malformed(_) => None,
        }
    }
}

fn malformed(what: impl Into<String>) -> ReceiptError {
    ReceiptError::Malformed(what.into())
}

impl Body {
    /// The value the signature covers.
    pub(crate) fn to_value(&self) -> Value {
        let results: Vec<Value> = self
            .results
            .iter()
            .map(|r| {
                json!({
                    "name": r.name,
                    "entry_digest": r.entry_digest.to_hex(),
                    "passed": r.passed,
                    "tree": r.tree.as_deref().unwrap_or(UNBOUND),
                    "evidence_class": r.evidence_class,
                    "origin": r.origin.as_str(),
                    "capture": r.capture.to_string(),
                })
            })
            .collect();
        let review = self
            .review
            .as_ref()
            .map(|r| json!({"digest": r.digest.to_hex(), "content": r.content}));

        json!({
            "format": FORMAT,
            "commit": self.commit,
            "tree": self.tree,
            "list_digest": self.list_digest.to_hex(),
            "results": results,
            "review": review,
            "reviewer_definitions": self.reviewer_definitions.map(|d| d.to_hex()),
            "follows": self.follows.map(|d| d.to_hex()),
            "executable": self.executable.to_hex(),
        })
    }

    /// The body `value` spells, under a strict schema.
    fn from_value(value: Value) -> Result<Self, ReceiptError> {
        let mut f = Fields::of(value, "body")?;
        let format = f.take("format")?.as_u64();
        if format != Some(FORMAT) {
            return Err(malformed(format!("format version is not {FORMAT}")));
        }
        let commit = text(f.take("commit")?, "commit")?;
        let tree = text(f.take("tree")?, "tree")?;
        let list_digest = digest(f.take("list_digest")?, "list_digest")?;
        let results = match f.take("results")? {
            Value::Array(items) => items
                .into_iter()
                .map(Outcome::from_value)
                .collect::<Result<_, _>>()?,
            _ => return Err(malformed("results is not a list")),
        };
        let review = optional(f.take("review")?, Review::from_value)?;
        let reviewer_definitions = optional(f.take("reviewer_definitions")?, |v| {
            digest(v, "reviewer_definitions")
        })?;
        let follows = optional(f.take("follows")?, |v| digest(v, "follows"))?;
        let executable = digest(f.take("executable")?, "executable")?;
        f.finish()?;

        Ok(Self {
            commit,
            tree,
            list_digest,
            results,
            review,
            reviewer_definitions,
            follows,
            executable,
        })
    }
}

impl Outcome {
    fn from_value(value: Value) -> Result<Self, ReceiptError> {
        let mut f = Fields::of(value, "result")?;
        let name = text(f.take("name")?, "name")?;
        let entry_digest = digest(f.take("entry_digest")?, "entry_digest")?;
        let passed = f
            .take("passed")?
            .as_bool()
            .ok_or_else(|| malformed("passed is not true or false"))?;
        let tree = match text(f.take("tree")?, "tree")? {
            t if t == UNBOUND => None,
            t if object_id(&t) => Some(t),
            _ => {
                return Err(malformed(
                    "a result's tree is not a Git object id or unbound",
                ));
            }
        };
        let evidence_class = text(f.take("evidence_class")?, "evidence_class")?;
        let origin = Origin::parse(&text(f.take("origin")?, "origin")?)
            .ok_or_else(|| malformed("origin is not fresh or reused"))?;
        let capture = address(&text(f.take("capture")?, "capture")?)?;
        f.finish()?;

        Ok(Self {
            name,
            entry_digest,
            passed,
            tree,
            evidence_class,
            origin,
            capture,
        })
    }
}

impl Review {
    fn from_value(value: Value) -> Result<Self, ReceiptError> {
        let mut f = Fields::of(value, "review")?;
        let digest = digest(f.take("digest")?, "digest")?;
        let content = text(f.take("content")?, "content")?;
        f.finish()?;

        Ok(Self { digest, content })
    }
}

/// An object whose fields are taken one by one, so that one left over
/// is refused.
struct Fields {
    map: Map<String, Value>,
    what: &'static str,
}

impl Fields {
    fn of(value: Value, what: &'static str) -> Result<Self, ReceiptError> {
        match value {
            Value::Object(map) => Ok(Self { map, what }),
            _ => Err(malformed(format!("{what} is not an object"))),
        }
    }

    fn take(&mut self, name: &str) -> Result<Value, ReceiptError> {
        self.map
            .remove(name)
            .ok_or_else(|| malformed(format!("{} has no {name}", self.what)))
    }

    fn finish(self) -> Result<(), ReceiptError> {
        match self.map.keys().next() {
            Some(name) => Err(malformed(format!(
                "{} has an unknown field {name}",
                self.what
            ))),
            None => Ok(()),
        }
    }
}

fn text(value: Value, what: &str) -> Result<String, ReceiptError> {
    match value {
        Value::String(s) => Ok(s),
        _ => Err(malformed(format!("{what} is not text"))),
    }
}

fn digest(value: Value, what: &str) -> Result<Digest, ReceiptError> {
    Digest::from_hex(&text(value, what)?).map_err(|source| ReceiptError::Hex {
        what: what.to_owned(),
        source,
    })
}

/// The address `text` spells in its one input form, `<writer id>:<seq>`.
fn address(text: &str) -> Result<Address, ReceiptError> {
    match Address::parse(text) {
        Ok((address, None)) if address.to_string() == text => Ok(address),
        _ => Err(malformed("capture is not a <writer id>:<seq> address")),
    }
}

fn optional<T>(
    value: Value,
    read: impl FnOnce(Value) -> Result<T, ReceiptError>,
) -> Result<Option<T>, ReceiptError> {
    match value {
        Value::Null => Ok(None),
        other => read(other).map(Some),
    }
}

/// Whether any object of `bytes`, which are JSON, names a field twice:
/// the value a parser keeps would depend on the parser.
fn has_duplicate_key(bytes: &[u8]) -> bool {
    // One entry per open container: the names an object holds so far.
    let mut open: Vec<Option<BTreeSet<String>>> = Vec::new();
    let (mut key_next, mut i) = (false, 0);
    while i < bytes.len() {
        match bytes[i] {
            b'"' => {
                let start = i;
                i = string_end(bytes, i);
                if key_next {
                    key_next = false;
                    if repeats(&mut open, &bytes[start..=i]) {
                        return true;
                    }
                }
            }
            b'{' => {
                open.push(Some(BTreeSet::new()));
                key_next = true;
            }
            b'[' => {
                open.push(None);
                key_next = false;
            }
            b'}' | b']' => {
                open.pop();
                key_next = false;
            }
            b',' => key_next = matches!(open.last(), Some(Some(_))),
            _ => {}
        }
        i += 1;
    }

    false
}

/// The index of the quote that closes the string opening at `start`, or
/// of the last byte when it never closes.
fn string_end(bytes: &[u8], start: usize) -> usize {
    let mut i = start + 1;
    while i < bytes.len() && bytes[i] != b'"' {
        i += if bytes[i] == b'\\' { 2 } else { 1 };
    }

    i.min(bytes.len().saturating_sub(1))
}

/// Notes the field name `literal` spells in the innermost open object,
/// and says whether it was there already.
fn repeats(open: &mut [Option<BTreeSet<String>>], literal: &[u8]) -> bool {
    let name: String = serde_json::from_slice(literal).unwrap_or_default();

    match open.last_mut() {
        Some(Some(names)) => !names.insert(name),
        _ => false,
    }
}

/// A body, the key that signed it and its signature.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Receipt {
    pub(crate) body: Body,
    pub(crate) public: PublicKey,
    pub(crate) signature: Signature,
}

impl Receipt {
    /// `body`, signed by `key` under the result receipt's domain tag.
    ///
    /// # Errors
    ///
    /// Fails when the body has no canonical encoding.
    pub(crate) fn sign(key: &DeviceKey, body: Body) -> Result<Self, KeyError> {
        let signature = key.sign(SignatureKind::ResultReceipt, &body.to_value())?;

        Ok(Self {
            body,
            public: key.public(),
            signature,
        })
    }

    /// Checks the signature, under the result receipt's domain tag.
    ///
    /// # Errors
    ///
    /// Fails when it does not verify.
    pub(crate) fn verify(&self) -> Result<(), KeyError> {
        verify(
            &self.public,
            SignatureKind::ResultReceipt,
            &self.body.to_value(),
            &self.signature,
        )
    }

    /// What `parinn result-receipt make` prints.
    pub(crate) fn to_value(&self) -> Value {
        json!({
            "body": self.body.to_value(),
            "public_key": self.public.to_string(),
            "signature": self.signature.to_string(),
        })
    }

    /// The receipt `bytes` spell.
    ///
    /// # Errors
    ///
    /// Fails past the size cap and on anything the strict schema
    /// refuses.
    pub(crate) fn parse(bytes: &[u8]) -> Result<Self, ReceiptError> {
        if bytes.len() > MAX_SIZE {
            return Err(ReceiptError::Oversize { size: bytes.len() });
        }
        let value: Value = serde_json::from_slice(bytes).map_err(ReceiptError::Json)?;
        if has_duplicate_key(bytes) {
            return Err(malformed("an object repeats a field"));
        }
        let mut f = Fields::of(value, "receipt")?;
        let body = Body::from_value(f.take("body")?)?;
        let public = PublicKey::from_hex(&text(f.take("public_key")?, "public_key")?)
            .map_err(ReceiptError::Key)?;
        let signature = Signature::from_hex(&text(f.take("signature")?, "signature")?)
            .map_err(ReceiptError::Key)?;
        f.finish()?;

        Ok(Self {
            body,
            public,
            signature,
        })
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
pub(crate) use tests::{capture as test_capture, device as test_device};
