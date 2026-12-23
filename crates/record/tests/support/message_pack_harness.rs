//! What the `message_pack_decoder` fuzz target checks of any input, run
//! over its seed corpus too.

use record::{canonical, message_pack};
use serde_json::Value;

/// A positional record, so the fuzzer reaches a typed decode.
type Typed = (u64, String, Option<i64>, Value);

/// Decodes `data` as a free-form and as a typed value: what either
/// accepts is the one spelling of that value, and a free-form value
/// holds safe integers alone.
pub fn decode(data: &[u8]) {
    if let Ok(value) = message_pack::decode::<Value>(data) {
        assert_eq!(message_pack::encode(&value).ok().as_deref(), Some(data));
        assert!(canonical::encode(&value).is_ok(), "{value}");
    }
    if let Ok(typed) = message_pack::decode::<Typed>(data) {
        assert_eq!(message_pack::encode(&typed).ok().as_deref(), Some(data));
    }
}
