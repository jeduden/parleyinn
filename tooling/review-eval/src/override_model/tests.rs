use std::fs;

use testkit::TempDir;

use super::*;

const AGENT: &str = "---\nname: review-x\nmodel: opus\ntools: Read\n---\nmodel: stays\n";

fn tree_with(text: &str) -> TempDir {
    let root = TempDir::new().unwrap();
    let dir = root.path().join(".claude/agents");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("review-x.md"), text).unwrap();
    root
}

fn over(model: &str) -> Override {
    parse(&format!("review-x={model}")).unwrap()
}

#[test]
fn an_override_names_an_agent_and_an_alias_or_a_model_id() {
    for model in ["haiku", "sonnet", "opus", "claude-opus-4-1", "claude-x1"] {
        let o = parse(&format!("review-x={model}")).unwrap();
        assert_eq!((o.agent.as_str(), o.model.as_str()), ("review-x", model));
        assert_eq!(o.spec(), format!("review-x={model}"));
        assert_eq!(o.suffix(), format!("-review-x-{model}"));
    }
}

#[test]
fn an_override_out_of_shape_is_refused_naming_why() {
    let long = "a".repeat(65);
    let cases = [
        ("review-x", "is not <agent>=<model>"),
        ("=opus", "a name is lowercase"),
        ("-x=opus", "a name is lowercase"),
        ("Review=opus", "a name is lowercase"),
        ("../x=opus", "a name is lowercase"),
        (long.as_str(), "is not <agent>=<model>"),
        ("review-x=", "none of haiku, sonnet, opus"),
        ("review-x=gpt", "none of haiku, sonnet, opus"),
        ("review-x=Opus", "none of haiku, sonnet, opus"),
        ("review-x=claude-", "claude- model id"),
        ("review-x=claude-a-", "claude- model id"),
        ("review-x=claude-a--b", "claude- model id"),
        ("review-x=claude-a b", "claude- model id"),
        ("review-x=claude-a;b", "claude- model id"),
        ("review-x=opus=x", "claude- model id"),
    ];
    for (spec, want) in cases {
        let err = parse(spec).unwrap_err();
        assert!(err.contains(want), "{spec}: {err}");
    }
    let err = parse(&format!("{long}=opus")).unwrap_err();
    assert!(err.contains("a name is lowercase"), "{err}");
}

#[test]
fn the_rewrite_touches_the_front_matter_s_model_line_alone() {
    let out = rewrite(AGENT, "sonnet").unwrap();

    assert_eq!(
        out,
        "---\nname: review-x\nmodel: sonnet\ntools: Read\n---\nmodel: stays\n"
    );
    let crlf = rewrite("---\r\nmodel: opus\r\n---\r\nbody", "haiku").unwrap();
    assert_eq!(crlf, "---\r\nmodel: haiku\r\n---\r\nbody");
}

#[test]
fn the_rewrite_refuses_what_has_no_model_line_to_rewrite() {
    for (text, want) in [
        ("model: opus\n", "no front matter"),
        ("", "no front matter"),
        ("---\nmodel: opus\n", "not closed"),
        ("---\nname: x\n---\nmodel: opus\n", "names no model"),
    ] {
        let err = rewrite(text, "sonnet").unwrap_err();
        assert!(err.contains(want), "{text}: {err}");
    }
}

#[test]
fn applying_rewrites_the_agent_s_file_in_the_tree() {
    let root = tree_with(AGENT);

    over("sonnet").apply(root.path()).unwrap();

    let text = fs::read_to_string(root.path().join(".claude/agents/review-x.md")).unwrap();
    assert!(text.contains("model: sonnet\n"), "{text}");
}

#[test]
fn applying_names_why_it_could_not() {
    let root = tree_with(AGENT);
    let err = parse("review-y=opus")
        .unwrap()
        .apply(root.path())
        .unwrap_err();
    assert!(err.contains("no .claude/agents/review-y.md"), "{err}");

    let bare = tree_with("---\nname: x\n---\n");
    let err = over("opus").apply(bare.path()).unwrap_err();
    assert!(err.contains("names no model"), "{err}");

    let binary = tree_with("");
    fs::write(
        binary.path().join(".claude/agents/review-x.md"),
        [0xff, 0xfe],
    )
    .unwrap();
    let err = over("opus").apply(binary.path()).unwrap_err();
    assert!(err.contains("read "), "{err}");

    let locked = tree_with(AGENT);
    let file = locked.path().join(".claude/agents/review-x.md");
    let mut perms = fs::metadata(&file).unwrap().permissions();
    perms.set_readonly(true);
    fs::set_permissions(&file, perms).unwrap();
    // A read-only file refuses the write, but not to a user who may
    // override it, so the check holds only where the refusal happened.
    if let Err(err) = over("opus").apply(locked.path()) {
        assert!(err.contains("write "), "{err}");
    }
}

#[test]
fn a_link_is_no_agent_file() {
    let root = tree_with(AGENT);
    let dir = root.path().join(".claude/agents");
    std::os::unix::fs::symlink("/etc/hostname", dir.join("review-link.md")).unwrap();

    let err = parse("review-link=opus")
        .unwrap()
        .apply(root.path())
        .unwrap_err();

    assert!(err.contains("no .claude/agents/review-link.md"), "{err}");
}
