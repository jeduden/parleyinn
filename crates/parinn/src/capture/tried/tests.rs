use super::*;

#[test]
fn what_failed_is_tried_again_in_any_other_second() {
    let mut tried = Tried::default();
    assert!(tried.is_due(7), "it has not failed");

    tried.failed(7);

    assert!(!tried.is_due(7));
    assert!(tried.is_due(8));
    assert!(tried.is_due(6), "a clock moved back holds nothing up");
}
