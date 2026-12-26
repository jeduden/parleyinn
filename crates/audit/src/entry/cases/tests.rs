use serde_json::json;

use super::*;

/// The cases an entry of the fields `value` gives.
fn of(value: &Value) -> Option<Option<Cases>> {
    Cases::of(value.as_object().unwrap())
}

#[test]
fn an_entry_gives_all_three_fields_of_its_cases_or_none() {
    let cases = Cases {
        number: 2,
        first: 4,
        last: 5,
    };

    assert_eq!(of(&json!({"entry": 1})), Some(None));
    assert_eq!(
        of(&json!({"cases": 2, "first_time": 4, "last_time": 5})),
        Some(Some(cases))
    );
    for partial in [
        json!({"first_time": 4, "last_time": 5}),
        json!({"cases": 2, "last_time": 5}),
        json!({"cases": 2, "first_time": 4}),
    ] {
        assert_eq!(of(&partial), None, "{partial}");
    }
}

#[test]
fn cases_are_a_number_above_zero_and_times_in_order() {
    for wrong in [
        json!({"cases": 0, "first_time": 4, "last_time": 5}),
        json!({"cases": "2", "first_time": 4, "last_time": 5}),
        json!({"cases": 2, "first_time": 6, "last_time": 5}),
    ] {
        assert_eq!(of(&wrong), None, "{wrong}");
    }
}
