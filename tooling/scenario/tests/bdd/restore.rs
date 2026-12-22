//! The steps of SRS §5.6, restore and injection (INJ): `@INJ-03`, the
//! restore builder accepts only trusted text, proven by the
//! `restore_block` crate's `compile_fail` doctests and its source.

use std::process::Command;

use cucumber::{given, then, when};
use engineering::trusted_text::{blank, constructions};

use crate::World;

/// The `restore_block` crate's one source file.
const SOURCE: &str = "crates/restore_block/src/lib.rs";

/// What the restore steps track.
#[derive(Debug, Default)]
pub struct RestoreSteps {
    /// The crate's code, comments and literals blanked.
    code: String,
    /// What running the crate's doctests printed, once they passed.
    doctests: String,
}

fn steps(w: &mut World) -> &mut RestoreSteps {
    w.section::<RestoreSteps>()
}

#[given(regex = r"^the `restore_block` crate's code$")]
fn the_crate_s_code(w: &mut World) -> Result<(), String> {
    let checkout = engineering::Checkout::new(&testkit::repo_root());
    steps(w).code = blank(&checkout.read(SOURCE)?);
    Ok(())
}

/// The crate's doctests are the crate outside: each is a program of its
/// own that depends on `restore_block`.
#[when(
    regex = r"^a crate outside the `restore_block` crate tries to construct a TrustedText value$"
)]
fn an_outside_crate_constructs(w: &mut World) -> Result<(), String> {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let out = Command::new(cargo)
        .args(["test", "--doc", "--locked", "-p", "restore_block"])
        .current_dir(testkit::repo_root())
        .output()
        .map_err(|e| format!("run the doctests: {e}"))?;
    let printed = String::from_utf8_lossy(&out.stdout).into_owned();
    if !out.status.success() {
        return Err(format!(
            "the doctests failed: {printed}{}",
            String::from_utf8_lossy(&out.stderr)
        ));
    }
    steps(w).doctests = printed;
    Ok(())
}

/// Each way an outside crate might build one fails to compile, beside a
/// control that compiles with the same imports, so the failures are the
/// constructor's privacy and not a broken example.
#[then(
    regex = r"^the build fails because the TrustedText constructor is private to the `restore_block` crate$"
)]
fn the_build_fails(w: &mut World) -> Result<(), String> {
    let printed = &steps(w).doctests;
    let passed = |compile_fail: bool| {
        printed
            .lines()
            .filter(|l| l.contains("TrustedText") && l.ends_with("... ok"))
            .filter(|l| l.contains("- compile fail") == compile_fail)
            .count()
    };
    match (passed(true), passed(false)) {
        (3, 1) => Ok(()),
        other => Err(format!(
            "{other:?} compile_fail and control doctests passed, wanting (3, 1): {printed}"
        )),
    }
}

/// The problems of the whole repository's construction check.
fn construction_problems() -> Result<(), String> {
    let checkout = engineering::Checkout::new(&testkit::repo_root());
    engineering::outcome(constructions(&checkout))
}

/// The signature of each public function in `code`, from its name to
/// its body.
fn public_functions(code: &str) -> Vec<String> {
    code.split("pub fn ")
        .skip(1)
        .filter_map(|rest| rest.split_once('{'))
        .map(|(signature, _)| signature.split_whitespace().collect::<Vec<_>>().join(" "))
        .collect()
}

#[then(
    regex = r"^every field of TrustedText is private, and no public method or trait implementation builds one, except by copying an existing TrustedText, or changes one$"
)]
fn nothing_public_builds_or_changes(w: &mut World) -> Result<(), String> {
    // The check refuses every trait but those that cannot add to it, and
    // every `&mut` of it.
    construction_problems()?;
    let code = &steps(w).code;
    if !code.contains("pub struct TrustedText(String);") {
        return Err("TrustedText is no tuple struct of one private String".to_owned());
    }
    let methods: Vec<String> = code
        .split("\nimpl TrustedText {")
        .skip(1)
        .filter_map(|block| block.split_once("\n}"))
        .flat_map(|(block, _)| public_functions(block))
        .collect();
    if methods != ["as_str(&self) -> &str"] {
        return Err(format!("TrustedText has the public methods {methods:?}"));
    }
    Ok(())
}

#[then(
    regex = r"^TrustedText is built only from qualifying pins, sanitized structural fields and fixed text ParleyInn ships$"
)]
fn built_from_trusted_sources(w: &mut World) -> Result<(), String> {
    construction_problems()?;
    // The check holds each construction to the four constructors; the
    // pin's takes a pin only once it qualifies.
    let pin = steps(w)
        .code
        .split_once("fn pin(pin: &Pin) -> Option<Self> {")
        .and_then(|(_, rest)| rest.split_once("\n    }"))
        .ok_or("TrustedText has no pin constructor")?
        .0;
    if !pin.contains("pin.qualifies()") {
        return Err("the pin constructor does not ask whether the pin qualifies".to_owned());
    }
    Ok(())
}

#[then(regex = r"^the restore builder signature accepts no type but TrustedText$")]
fn builder_takes_trusted_text(w: &mut World) -> Result<(), String> {
    let builders: Vec<String> = public_functions(&steps(w).code)
        .into_iter()
        .filter(|f| f.starts_with("block"))
        .collect();
    if builders == ["block(pin_lines: &[TrustedText]) -> TrustedText"] {
        return Ok(());
    }
    Err(format!("the restore builder is {builders:?}"))
}
