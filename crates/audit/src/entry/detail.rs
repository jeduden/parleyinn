//! What an entry says in words of its own: each text an occurrence brings
//! as it is when it can only be what it is meant to be, else a fixed
//! phrase (T5).

use record::id::Address;

/// What chose a purge's ranges, as an entry says it: never text a
/// selector cannot spell.
fn selecting(scope: &str) -> String {
    let plain = !scope.is_empty()
        && scope.len() <= 220
        && scope
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || " _.:*-/+".contains(c));
    let scope = if plain {
        scope
    } else {
        "a scope no selector spells"
    };

    format!(", selected by {scope}")
}

/// The detail of a purge's entry: the range `scope`, erased for `reason`
/// by what stands behind it, and what `selected` it.
pub(super) fn purged(
    scope: &str,
    reason: &str,
    (by, behind): (&str, &str),
    selected: Option<&str>,
) -> String {
    format!(
        "purge of {} ({reason}) by {by} {}{}",
        shown(scope),
        shown(behind),
        selected.map(selecting).unwrap_or_default()
    )
}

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
