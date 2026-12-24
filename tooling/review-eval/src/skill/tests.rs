use std::fs;

use testkit::TempDir;

use super::*;

fn write(dir: &Path, rel: &str, body: &str) {
    let path = dir.join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, body).unwrap();
}

fn names(of: &[&str]) -> Vec<String> {
    of.iter().map(|n| (*n).to_owned()).collect()
}

#[test]
fn listed_takes_each_comma_separated_name_once() {
    assert_eq!(listed(" a, b-2 ,, a"), names(&["a", "b-2"]));
    assert!(listed("").is_empty());
}

#[test]
fn named_reads_the_skills_an_agent_file_lists_and_none_it_does_not() {
    let agent = |front: &str| format!("---\nname: x\n{front}---\n# X\n");

    assert_eq!(named(&agent("skills: a, b\n")), names(&["a", "b"]));
    assert!(named(&agent("")).is_empty());
    assert!(named("no front matter\n").is_empty());
}

#[test]
fn load_reads_each_skill_without_its_front_matter() {
    let dir = TempDir::new().unwrap();
    write(
        dir.path(),
        ".claude/skills/a/SKILL.md",
        "---\nname: a\nmetadata:\n  x: 1\n---\nDo A.\n",
    );
    write(dir.path(), ".claude/skills/b/SKILL.md", "Do B.\n");

    let got = load(dir.path(), &names(&["a", "b"])).unwrap();

    assert_eq!(got[0].text, "Do A.\n");
    assert_eq!(got[1].text, "Do B.\n");
}

#[test]
fn load_refuses_a_name_the_tree_holds_no_skill_for() {
    let dir = TempDir::new().unwrap();

    let err = load(dir.path(), &names(&["gone"])).unwrap_err();

    assert_eq!(
        err,
        "names the skill gone, but no file .claude/skills/gone/SKILL.md is there"
    );
}

#[test]
fn load_refuses_a_name_that_is_no_skill_name() {
    let dir = TempDir::new().unwrap();

    let err = load(dir.path(), &names(&["../x"])).unwrap_err();

    assert_eq!(err, "names the skill \"../x\", which is no skill name");
}

#[cfg(unix)]
#[test]
fn load_refuses_a_skill_a_link_leads_to() {
    let dir = TempDir::new().unwrap();
    write(dir.path(), "secret", "token\n");
    let skill = dir.path().join(".claude/skills/a");
    fs::create_dir_all(&skill).unwrap();
    std::os::unix::fs::symlink(dir.path().join("secret"), skill.join("SKILL.md")).unwrap();

    let err = load(dir.path(), &names(&["a"])).unwrap_err();

    assert!(err.starts_with("names the skill a, but no file"), "{err}");
    assert!(files(dir.path(), "a").unwrap().is_empty());
}

#[test]
fn load_refuses_skills_past_the_limit_together() {
    let dir = TempDir::new().unwrap();
    let half = "x".repeat(LIMIT / 2 + 1);
    write(dir.path(), ".claude/skills/a/SKILL.md", &half);
    write(dir.path(), ".claude/skills/b/SKILL.md", &half);

    let err = load(dir.path(), &names(&["a", "b"])).unwrap_err();

    assert!(err.ends_with("past the 65536 a run takes"), "{err}");
}

#[test]
fn prompt_names_each_skill_and_gives_its_text() {
    assert_eq!(prompt(&[]), None);
    let skill = Skill {
        name: "a".to_owned(),
        text: "Do A.\n".to_owned(),
    };

    assert_eq!(
        prompt(&[skill]).unwrap(),
        "Your definition names the skill `a`, from `.claude/skills/a/`. Follow it:\n\nDo A.\n"
    );
}

#[test]
fn files_list_every_file_of_a_skill_and_none_of_a_missing_one() {
    let dir = TempDir::new().unwrap();
    write(dir.path(), ".claude/skills/a/SKILL.md", "s\n");
    write(dir.path(), ".claude/skills/a/ref/list.md", "l\n");

    let got: Vec<String> = files(dir.path(), "a")
        .unwrap()
        .into_iter()
        .map(|(rel, _)| rel)
        .collect();

    assert_eq!(
        got,
        names(&[".claude/skills/a/SKILL.md", ".claude/skills/a/ref/list.md"])
    );
    assert!(files(dir.path(), "none").unwrap().is_empty());
}

#[test]
fn load_names_a_skill_file_that_does_not_read() {
    let dir = TempDir::new().unwrap();
    let skill = dir.path().join(".claude/skills/a");
    fs::create_dir_all(&skill).unwrap();
    fs::write(skill.join("SKILL.md"), [0xff]).unwrap();

    let err = load(dir.path(), &names(&["a"])).unwrap_err();

    assert!(err.starts_with("read .claude/skills/a/SKILL.md: "), "{err}");
}

#[test]
fn files_name_a_skill_that_is_no_directory() {
    let dir = TempDir::new().unwrap();
    write(dir.path(), ".claude/skills/a", "a file\n");

    let err = files(dir.path(), "a").unwrap_err();

    assert!(err.starts_with("read .claude/skills/a: "), "{err}");
}

#[test]
fn place_puts_a_skill_in_place_of_the_one_there() {
    let (tree, into) = (TempDir::new().unwrap(), TempDir::new().unwrap());
    write(tree.path(), ".claude/skills/a/SKILL.md", "new\n");
    write(tree.path(), ".claude/skills/a/ref/list.md", "l\n");
    write(into.path(), ".claude/skills/a/SKILL.md", "old\n");
    write(into.path(), ".claude/skills/a/gone.md", "old alone\n");

    place(tree.path(), "a", into.path()).unwrap();

    assert_eq!(
        files(into.path(), "a").unwrap(),
        files(tree.path(), "a").unwrap()
    );
}

#[test]
fn place_names_what_it_cannot_replace_or_read() {
    let (tree, main) = (TempDir::new().unwrap(), TempDir::new().unwrap());
    let skills = main.path().join(".claude/skills");
    fs::create_dir_all(&skills).unwrap();
    fs::write(skills.join("a"), "a file\n").unwrap();

    let err = place(tree.path(), "a", main.path()).unwrap_err();

    assert!(err.starts_with("remove "), "{err}");
    fs::create_dir_all(tree.path().join(".claude/skills")).unwrap();
    fs::write(tree.path().join(".claude/skills/b"), "a file\n").unwrap();
    let err = place(tree.path(), "b", main.path()).unwrap_err();
    assert!(err.starts_with("read .claude/skills/b: "), "{err}");
}

#[cfg(unix)]
#[test]
fn place_names_a_file_it_cannot_copy() {
    let (tree, main) = (TempDir::new().unwrap(), TempDir::new().unwrap());
    fs::create_dir_all(tree.path().join(".claude/skills/a")).unwrap();
    fs::write(tree.path().join(".claude/skills/a/SKILL.md"), "s\n").unwrap();
    std::os::unix::fs::symlink("/nonexistent/x", main.path().join(".claude")).unwrap();

    let err = place(tree.path(), "a", main.path()).unwrap_err();

    assert!(
        err.starts_with("copy .claude/skills/a/SKILL.md to "),
        "{err}"
    );
}

#[test]
fn place_named_puts_each_skill_an_agent_file_names_and_no_other() {
    let (tree, into) = (TempDir::new().unwrap(), TempDir::new().unwrap());
    for name in ["a", "b", "other"] {
        write(
            tree.path(),
            &format!(".claude/skills/{name}/SKILL.md"),
            name,
        );
    }

    place_named(tree.path(), "---\nskills: a, b\n---\n", into.path()).unwrap();

    let placed = |name: &str| into.path().join(dir_of(name)).join("SKILL.md").is_file();
    assert!(placed("a") && placed("b"));
    assert!(!placed("other"));
}

#[test]
fn place_named_fails_where_a_skill_it_places_does() {
    let (tree, into) = (TempDir::new().unwrap(), TempDir::new().unwrap());
    write(tree.path(), ".claude/skills/a/SKILL.md", "a");
    write(tree.path(), ".claude/skills/b/SKILL.md", "b");
    write(into.path(), ".claude/skills/b", "a file");

    let err = place_named(tree.path(), "---\nskills: a, b\n---\n", into.path()).unwrap_err();

    assert_eq!(
        Err(err.clone()),
        place(tree.path(), "b", into.path()),
        "{err}"
    );
}

#[test]
fn place_named_removes_and_writes_nothing_outside_the_tree() {
    let (dir, tree) = (TempDir::new().unwrap(), TempDir::new().unwrap());
    write(dir.path(), "kept/file", "kept\n");
    let into = dir.path().join("into");
    fs::create_dir_all(into.join(DIR)).unwrap();

    let placed = place_named(tree.path(), "---\nskills: ../../../kept\n---\n", &into);

    let kept = fs::read_to_string(dir.path().join("kept/file"));
    assert_eq!(kept.ok().as_deref(), Some("kept\n"), "removed {placed:?}");
    assert_eq!(
        placed.unwrap_err(),
        "names the skill \"../../../kept\", which is no skill name"
    );
}

#[test]
fn files_read_nothing_outside_the_skills() {
    let dir = TempDir::new().unwrap();
    write(dir.path(), "secret/file", "token\n");
    fs::create_dir_all(dir.path().join(DIR)).unwrap();

    let err = files(dir.path(), "../../secret").unwrap_err();

    assert_eq!(
        err,
        "names the skill \"../../secret\", which is no skill name"
    );
}

#[test]
fn an_empty_name_is_no_skill_name() {
    let (tree, into) = (TempDir::new().unwrap(), TempDir::new().unwrap());
    write(into.path(), ".claude/skills/a/SKILL.md", "a\n");

    let err = place(tree.path(), "", into.path()).unwrap_err();

    assert_eq!(err, "names the skill \"\", which is no skill name");
    assert!(into.path().join(dir_of("a")).is_dir());
}

#[test]
fn place_keeps_the_skill_there_when_the_new_one_does_not_read() {
    let (tree, into) = (TempDir::new().unwrap(), TempDir::new().unwrap());
    write(tree.path(), ".claude/skills/a", "a file\n");
    write(into.path(), ".claude/skills/a/SKILL.md", "old\n");

    let err = place(tree.path(), "a", into.path()).unwrap_err();

    assert!(err.starts_with("read .claude/skills/a: "), "{err}");
    let kept = fs::read_to_string(into.path().join(".claude/skills/a/SKILL.md"));
    assert_eq!(kept.ok().as_deref(), Some("old\n"));
}
