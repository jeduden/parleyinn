use super::*;
use testkit::TempDir;

fn needs_of(bytes: &[u8]) -> io::Result<Needs> {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("p");
    std::fs::write(&path, bytes).unwrap();
    needs(path.to_str().unwrap())
}

/// A 32 bit ELF file with a null header and then `PT_INTERP`.
pub(crate) fn elf32(name: &[u8]) -> Vec<u8> {
    let mut bytes = vec![0; 52 + 2 * 32];
    bytes[..6].copy_from_slice(b"\x7fELF\x01\x01");
    bytes[28] = 52;
    bytes[42] = 32;
    bytes[44] = 2;
    bytes[84] = 3;
    let at = u32::try_from(bytes.len()).unwrap().to_le_bytes();
    bytes[88..92].copy_from_slice(&at);
    bytes[100] = u8::try_from(name.len()).unwrap();
    bytes.extend_from_slice(name);
    bytes
}

#[test]
fn a_script_names_its_interpreter() {
    let needs = needs_of(b"#! /bin/sh -e\necho\n").unwrap();

    assert_eq!(needs, Needs::Interpreter("/bin/sh".to_owned()));
}

#[test]
fn an_elf_program_names_its_loader() {
    let needs = needs_of(&elf32(b"/lib/ld.so\0")).unwrap();

    assert_eq!(needs, Needs::Loader("/lib/ld.so".to_owned()));
}

#[test]
fn a_program_with_neither_needs_nothing() {
    let mut fixed = elf32(b"");
    fixed[84] = 1;

    assert_eq!(needs_of(&fixed).unwrap(), Needs::Nothing);
    assert_eq!(needs_of(b"data").unwrap(), Needs::Nothing);
}

#[test]
fn a_program_it_cannot_read_is_an_error() {
    let mut big = elf32(b"");
    big[5] = 2;
    for (bytes, told) in [
        (b"#!\n".to_vec(), "#! line names no interpreter"),
        (b"#!\xff\n".to_vec(), "#! line is not text"),
        (b"\x7fELF".to_vec(), "short ELF file"),
        (big, "big-endian ELF file"),
        (elf32(b"\xff"), "loader name"),
    ] {
        let error = needs_of(&bytes).unwrap_err().to_string();
        assert!(error.contains(told), "{bytes:?}: {error}");
    }
    assert!(needs("/nonexistent").is_err());
}

/// A 64 bit ELF file with a null header and then `PT_INTERP`.
fn elf64(name: &[u8]) -> Vec<u8> {
    let mut bytes = vec![0; 64 + 2 * 56];
    bytes[..6].copy_from_slice(b"\x7fELF\x02\x01");
    bytes[32] = 64;
    bytes[54] = 56;
    bytes[56] = 2;
    bytes[120] = 3;
    let at = u64::try_from(bytes.len()).unwrap().to_le_bytes();
    bytes[128..136].copy_from_slice(&at);
    bytes[152] = u8::try_from(name.len()).unwrap();
    bytes.extend_from_slice(name);
    bytes
}

#[test]
fn a_wide_elf_program_names_its_loader() {
    let needs = needs_of(&elf64(b"/lib64/ld.so\0")).unwrap();

    assert_eq!(needs, Needs::Loader("/lib64/ld.so".to_owned()));
}

#[test]
fn a_pipe_or_a_device_is_refused_without_waiting_for_a_writer() {
    let dir = TempDir::new().unwrap();
    let pipe = dir.path().join("pipe");
    let made = std::process::Command::new("mkfifo").arg(&pipe).status();
    assert!(made.unwrap().success());

    for path in [pipe.to_str().unwrap(), "/dev/null"] {
        let error = open_file(path).unwrap_err();

        assert_eq!(error.to_string(), "not a file", "{path}");
    }
}

#[test]
fn a_cut_off_elf_program_is_an_error_and_not_taken_to_need_nothing() {
    let whole = elf32(b"/lib/ld.so\0");
    // In the program headers, and in the loader's name.
    for len in [60, 90, whole.len() - 4] {
        assert!(needs_of(&whole[..len]).is_err(), "{len}");
    }
}

#[test]
fn a_loader_name_too_long_to_read_is_refused() {
    let mut bytes = elf32(b"a");
    // The segment's size, too large for the one byte `elf32` writes.
    bytes[52 + 32 + 16..52 + 32 + 20].copy_from_slice(&4097u32.to_le_bytes());

    let error = needs_of(&bytes).unwrap_err();

    assert_eq!(error.to_string(), "loader name too long");
}
