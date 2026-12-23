use super::*;
use testkit::TempDir;

#[test]
fn a_descriptor_kept_across_a_program_start_is_named() {
    let dir = TempDir::new().unwrap();
    fs::create_dir_all(dir.path().join("fd")).unwrap();
    fs::create_dir_all(dir.path().join("fdinfo")).unwrap();
    for (number, info) in [
        ("1", "flags:\t0100000"),
        ("3", "pos:\t0\nflags:\t0100000"),
        ("4", "flags:\t02100000"),
        ("5", "pos:\t0"),
        ("6", ""),
        ("other", ""),
    ] {
        fs::write(dir.path().join("fd").join(number), "").unwrap();
        fs::write(dir.path().join("fdinfo").join(number), info).unwrap();
    }

    assert_eq!(inherited(dir.path()).unwrap(), [3, 5, 6]);
}
