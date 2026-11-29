use super::check;
use crate::Error;

#[test]
fn attributes_that_convert_nothing_pass() {
    let text = b"# merge drivers\n*.md merge=mdsmith\n\n*.png binary -diff\n";
    assert!(check(text).is_ok());
    assert!(check(b"").is_ok());
}

#[test]
fn a_converting_attribute_in_any_form_is_refused() {
    for line in [
        "* text=auto",
        "*.sh eol=lf",
        "*.bat -crlf",
        "*.c filter=lfs",
        "*.c !ident",
        "*.txt working-tree-encoding=UTF-16",
        "*.rs   diff   text",
    ] {
        let result = check(line.as_bytes());
        assert!(matches!(result, Err(Error::Unsupported(_))), "{line}");
    }
}

#[test]
fn a_macro_or_a_quoted_pattern_is_refused() {
    for text in [&b"[attr]mine text\n"[..], b"\"a b\" diff\n"] {
        let result = check(text);
        assert!(matches!(result, Err(Error::Unsupported(_))), "{result:?}");
    }
}
