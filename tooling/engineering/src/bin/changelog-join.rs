//! `changelog-join <version> <date>`: at a release, joins the entry files
//! under `docs/changelog` into `CHANGELOG.md`'s section for the version
//! and removes them. Run at the repository root. It reads no clock.

use std::io;
use std::path::Path;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();

    ExitCode::from(engineering::changelog::run(
        Path::new("."),
        &args,
        &mut io::stderr(),
    ))
}
