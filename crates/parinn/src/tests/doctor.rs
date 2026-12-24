//! `parinn doctor` on the counters (OPS-03).

use super::*;

#[test]
fn doctor_fails_while_a_counter_rose_since_the_last_acknowledgement() {
    let mut p = Process::new();
    assert_eq!(
        p.invoke(&["doctor"], &DEV),
        (
            EXIT_OK,
            format!(
                "no home at {} yet: nothing to diagnose\n",
                p.parinn_home().display()
            ),
            String::new()
        )
    );
    p.invoke(&["counter", "ack"], &DEV);
    assert_eq!(
        p.invoke(&["doctor"], &DEV),
        (
            EXIT_OK,
            "no counter rose since the counters were last acknowledged\n".into(),
            String::new()
        )
    );
    p.lines = vec!["not json".to_owned()];
    p.invoke(&["hook", "UserPromptSubmit"], &DEV);
    p.invoke(&["hook", "UserPromptSubmit"], &DEV);

    assert_eq!(
        p.invoke(&["doctor"], &DEV),
        (
            EXIT_FAILURE,
            "counter hook_rejected rose by 2 since the counters were last acknowledged\n".into(),
            String::new()
        )
    );
    let (code, out, _) = p.invoke(&["doctor", "--json"], &DEV);
    assert_eq!(code, EXIT_FAILURE);
    assert_eq!(
        out,
        "{\"commands\":[],\"recovery_key\":\"kept\",\"risen\":{\"hook_rejected\":2}}\n"
    );

    p.invoke(&["counter", "ack"], &DEV);
    let (code, out, _) = p.invoke(&["doctor", "--json"], &DEV);
    assert_eq!(
        (code, out.as_str()),
        (
            EXIT_OK,
            "{\"commands\":[],\"recovery_key\":\"kept\",\"risen\":{}}\n"
        )
    );
}
