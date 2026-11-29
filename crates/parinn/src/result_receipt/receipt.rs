//! The result receipt (ENG-42, ENG-44): a body the node's device key
//! signs under the result receipt's domain tag, parsed under a strict
//! schema within a size cap. The body's canonical encoding is what the
//! signature covers (PRV-12).

use std::fmt;

use key::KeyError;
use key::signing::{DeviceKey, PublicKey, Signature, SignatureKind, verify};
use record::digest::Digest;
use serde_json::{Map, Value, json};

/// The body's format version.
pub(crate) const FORMAT: u64 = 1;

/// The most bytes a receipt may hold (ENG-44).
pub(crate) const MAX_SIZE: usize = 1 << 20;

/// The evidence class of a result whose capture is not bound to the
/// receipt: the node's word for it (LANE-05).
pub(crate) const CLAIM: &str = "claim";

/// The evidence class a result needs to answer a check (LANE-05).
pub(crate) const OWN_CHECK: &str = "own check";

/// One check's recorded result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Outcome {
    pub(crate) name: String,
    /// The digest of the check's entry in the list of checks.
    pub(crate) entry_digest: Digest,
    pub(crate) exit_status: i32,
    pub(crate) evidence_class: String,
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
    /// The digest of the earlier receipt this one names.
    pub(crate) follows: Option<Digest>,
    /// The digest of the `parinn` executable that signed it.
    pub(crate) executable: Digest,
}

/// Why a receipt does not read.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum ReceiptError {
    Oversize { size: usize },
    Malformed(String),
}

impl fmt::Display for ReceiptError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Oversize { size } => {
                write!(f, "receipt of {size} bytes is over the {MAX_SIZE} byte cap")
            }
            Self::Malformed(what) => write!(f, "malformed receipt: {what}"),
        }
    }
}

impl std::error::Error for ReceiptError {}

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
                    "exit_status": r.exit_status,
                    "evidence_class": r.evidence_class,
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
        let follows = optional(f.take("follows")?, |v| digest(v, "follows"))?;
        let executable = digest(f.take("executable")?, "executable")?;
        f.finish()?;

        Ok(Self {
            commit,
            tree,
            list_digest,
            results,
            review,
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
        let exit_status = f
            .take("exit_status")?
            .as_i64()
            .and_then(|n| i32::try_from(n).ok())
            .ok_or_else(|| malformed("exit_status is not an integer"))?;
        let evidence_class = text(f.take("evidence_class")?, "evidence_class")?;
        f.finish()?;

        Ok(Self {
            name,
            entry_digest,
            exit_status,
            evidence_class,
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
    Digest::from_hex(&text(value, what)?).map_err(|e| malformed(format!("{what}: {e}")))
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
        let value: Value = serde_json::from_slice(bytes).map_err(|e| malformed(e.to_string()))?;
        let mut f = Fields::of(value, "receipt")?;
        let body = Body::from_value(f.take("body")?)?;
        let public = PublicKey::from_hex(&text(f.take("public_key")?, "public_key")?)
            .map_err(|e| malformed(e.to_string()))?;
        let signature = Signature::from_hex(&text(f.take("signature")?, "signature")?)
            .map_err(|e| malformed(e.to_string()))?;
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
pub(crate) use tests::device as test_device;
