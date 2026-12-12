use super::*;

fn call(args: &[&str]) -> (u8, String, String) {
    let root = TempDir::new().unwrap();
    let host = FakeHost::new(root.path());
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = run_with(
        &host,
        args.iter().map(|a| (*a).to_owned()),
        None,
        &mut out,
        &mut err,
    );
    (
        code,
        String::from_utf8(out).unwrap(),
        String::from_utf8(err).unwrap(),
    )
}

#[test]
fn override_model_rewrites_one_agent_s_model_in_the_tree() {
    let root = TempDir::new().unwrap();
    let dir = root.path().join(".claude/agents");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("review-x.md"), "---\nmodel: opus\n---\nbody\n").unwrap();
    let tree = text(root.path());

    let (code, out, err) = call(&[
        "override-model",
        "--tree",
        &tree,
        "--override",
        "review-x=sonnet",
    ]);

    assert_eq!((code, err.as_str()), (EXIT_OK, ""));
    assert_eq!(out, "review-x now runs on sonnet\n");
    assert_eq!(
        fs::read_to_string(dir.join("review-x.md")).unwrap(),
        "---\nmodel: sonnet\n---\nbody\n"
    );
}

#[test]
fn override_model_refuses_what_is_not_an_override_of_an_agent_in_the_tree() {
    let root = TempDir::new().unwrap();
    let tree = text(root.path());

    let (code, _, err) = call(&["override-model", "--tree", &tree, "--override", "x=gpt"]);
    assert_eq!(code, EXIT_FAILURE);
    assert!(err.contains("override model"), "{err}");

    let (code, _, err) = call(&["override-model", "--tree", &tree, "--override", "x=opus"]);
    assert_eq!(code, EXIT_FAILURE);
    assert!(err.contains("no .claude/agents/x.md"), "{err}");

    let (code, _, _) = call(&["override-model", "--tree", &tree]);
    assert_eq!(code, EXIT_USAGE);
    let (code, _, _) = call(&[
        "override-model",
        "--override",
        "x=opus",
        "--tree",
        &tree,
        "--x",
    ]);
    assert_eq!(code, EXIT_USAGE);
}
