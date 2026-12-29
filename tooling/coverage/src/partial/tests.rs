use super::*;
use crate::tests::FakeHost;

const REPORT: &str = "cargo llvm-cov report";
const LENIENT: &str = "cargo llvm-cov report --failure-mode all";

/// llvm-profdata's warning of the partial profile `name`.
fn cut_short(name: &str) -> String {
    format!(
        "warning: /w/target/llvm-cov-target/{name}.profraw: invalid instrumentation profile \
         data (file header is corrupt)\n"
    )
}

/// A host whose first report fails, and whose lenient one prints
/// `stderr`.
fn failing(stderr: String) -> FakeHost {
    FakeHost {
        fail_once: Some(REPORT).into(),
        reports: std::cell::RefCell::new(["lcov".to_owned()].into()),
        stderr,
        ..FakeHost::default()
    }
}

fn run(host: &FakeHost) -> Result<String, String> {
    report(host, &["llvm-cov", "report"].map(str::to_owned))
}

#[test]
fn a_report_that_reads_every_profile_is_taken_as_it_comes() {
    let host = FakeHost {
        reports: std::cell::RefCell::new(["lcov".to_owned()].into()),
        ..FakeHost::default()
    };

    assert_eq!(run(&host), Ok("lcov".to_owned()));
    assert_eq!(*host.calls.borrow(), [REPORT]);
}

#[test]
fn a_partial_profile_is_left_out_and_warned_of() {
    let host = failing(cut_short("p-1-2_0"));

    assert_eq!(run(&host), Ok("lcov".to_owned()));
    assert_eq!(
        *host.calls.borrow(),
        [
            REPORT,
            LENIENT,
            "warn left out 1 profile cut short: p-1-2_0; a program killed while it exits \
             leaves one, and the lines only it ran count as missed",
        ]
    );
}

#[test]
fn more_partial_profiles_than_a_few_fail_the_report() {
    let names = |n: usize| (0..n).map(|i| cut_short(&format!("p{i}"))).collect();

    assert!(run(&failing(names(MOST_LEFT_OUT))).is_ok());

    let host = failing(names(MOST_LEFT_OUT + 1));
    assert_eq!(
        run(&host).unwrap_err(),
        "4 profiles cut short: p0, p1, p2, p3; at most 3 may be left out, so look for what \
         stops the programs under test as they exit"
    );
    assert_eq!(*host.calls.borrow(), [REPORT, LENIENT]);
}

#[test]
fn a_failure_partial_profiles_do_not_explain_stands() {
    let other = "warning: /w/p.profraw: unsupported instrumentation profile format version\n";
    for stderr in [
        String::new(),
        "warning: 3 functions have mismatched data\n".to_owned(),
        cut_short("p1") + other,
    ] {
        let host = failing(stderr);

        assert_eq!(run(&host).unwrap_err(), format!("{REPORT}: exit status: 1"));
        assert_eq!(*host.calls.borrow(), [REPORT, LENIENT]);
    }
}

#[test]
fn a_report_that_fails_without_them_too_keeps_the_first_error() {
    let host = FakeHost {
        fail_on: Some(REPORT),
        ..FakeHost::default()
    };

    assert_eq!(run(&host).unwrap_err(), format!("{REPORT}: exit status: 1"));
    assert_eq!(*host.calls.borrow(), [REPORT, LENIENT]);
}

#[test]
fn partial_profiles_are_named_by_file() {
    let stderr = cut_short("a-1-2_0") + "error: x\n" + &cut_short("b-3-4_1");

    assert_eq!(partial_profiles(&stderr), Some(vec!["a-1-2_0", "b-3-4_1"]));
    assert_eq!(partial_profiles("error: no profile can be merged\n"), None);
}

#[test]
fn count_agrees_with_its_number() {
    assert_eq!(count(1), "1 profile");
    assert_eq!(count(2), "2 profiles");
}
