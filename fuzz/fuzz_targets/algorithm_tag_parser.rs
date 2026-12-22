//! ENG-07, PRV-11: the parsers of a stored public key and signature on
//! hostile text. Neither may panic, and what either accepts must be
//! tagged and print as it was read, so no second spelling of a key or a
//! signature exists.
#![no_main]

use key::signing::{PublicKey, Signature};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    if let Ok(public) = PublicKey::parse(text) {
        assert_eq!(public.to_string(), text);
    }
    if let Ok(signature) = Signature::parse(text) {
        assert_eq!(signature.to_string(), text);
    }
});
