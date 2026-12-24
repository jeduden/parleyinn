//! `drift-plan` prints the shards of CI's drift job, and whether they
//! inject every case: they do on a run with no `DRIFT_SINCE`, else they
//! inject those the change since that revision selects (ENG-27). It
//! reads the checkout it runs in. It is repository tooling and never
//! ships.

use std::io;
use std::path::Path;
use std::process::ExitCode;

fn main() -> ExitCode {
    let since = std::env::var("DRIFT_SINCE").ok();
    let code = drift::run_plan(
        Path::new("."),
        since.as_deref(),
        &mut io::stdout(),
        &mut io::stderr(),
    );

    ExitCode::from(code)
}
