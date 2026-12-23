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
