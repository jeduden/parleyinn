//! What an entry says in words of its own: each text an occurrence brings
//! as it is when it can only be what it is meant to be, else a fixed
//! phrase (T5).

use record::id::Address;

/// `key` as an entry may hold it: as it is when it holds only the
/// characters a settings key or a provenance class can, else a fixed
/// phrase. The audit log owns this filter, so it trusts no caller to
/// have checked the key (T5).
pub(super) fn shown(key: &str) -> &str {
    let plain = !key.is_empty()
        && key.len() <= 160
        && key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "_.:*-".contains(c));
    if plain {
        key
    } else {
        "a key no settings key spells"
    }
}

/// What an entry says of one residue of a pending purge: `why` it is
/// pending, `what` is left and, where it is known, `at` which address.
pub(super) fn residue(why: &str, what: &str, at: Option<&str>) -> String {
    let at = at.map_or(String::new(), |at| format!(" {}", shown(at)));

    format!("{why}; not cleared: {what}{at}")
}

/// The act `text` names, in the one form an entry writes an address in.
pub(super) fn act_of(text: &str) -> Option<Address> {
    let (act, _) = Address::parse(text).ok()?;

    (act.to_string() == text).then_some(act)
}

/// `text` as it is when it can be one ParleyInn ships for a principal act,
/// else a fixed phrase: letters, spaces and hyphens, as an operation and
/// what an act did are written.
pub(super) fn fixed(text: &str) -> &str {
    let plain = !text.is_empty()
        && text.len() <= 80
        && text
            .chars()
            .all(|c| c.is_ascii_lowercase() || " -".contains(c));
    if plain {
        text
    } else {
        "a text no principal act is noted with"
    }
}
