use super::*;

fn parse(line: &str) -> Result<Options, UsageError> {
    Options::parse(line.split_whitespace().map(str::to_owned))
}

#[test]
fn every_option_is_read() {
    let options = parse("--checkout c --report r --timeout 5 --env A --env B -- cargo test --");

    let options = options.unwrap();
    assert_eq!(options.timeout, Duration::from_secs(5));
    assert_eq!(options.env, ["A", "B"]);
    assert_eq!(options.command, ["cargo", "test", "--"]);
}

#[test]
fn a_bad_command_line_says_why() {
    for (line, why) in [
        ("--checkout", "--checkout needs a value"),
        ("--timeout x -- a", "not a number of seconds: x"),
        ("--shell sh -- a", "unknown option --shell"),
        ("--checkout c --report r", "no command to run"),
        ("--report r -- a", "no --checkout"),
        ("--checkout c -- a", "no --report"),
    ] {
        assert_eq!(parse(line).unwrap_err().to_string(), why, "{line}");
    }
}

#[test]
fn a_bad_timeout_keeps_its_cause() {
    let error = parse("--timeout x -- a").unwrap_err();

    assert!(std::error::Error::source(&error).is_some());
}

#[test]
fn a_check_may_run_an_hour_when_no_time_is_given() {
    let options = parse("--checkout c --report r -- a").unwrap();

    assert_eq!(options.timeout, Duration::from_secs(3600));
}

#[test]
fn a_report_to_lock_to_is_read() {
    let args = "--checkout c --report r --restrict-to l -- true";
    let options = Options::parse(args.split(' ').map(str::to_owned)).unwrap();

    assert_eq!(options.restrict_to, Some("l".into()));
}
