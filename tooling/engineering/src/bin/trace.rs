//! `trace <id>`: prints one requirement's text, scenario, bound step
//! definitions, ADRs and plans, read from the checkout it is run in.

use std::path::Path;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [id] = args.as_slice() else {
        eprintln!("usage: trace <requirement id>, run at the repository root");
        return ExitCode::from(2);
    };
    match engineering::trace::trace(Path::new("."), id) {
        Ok(report) => {
            print!("{report}");
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("trace: {err}");
            ExitCode::FAILURE
        }
    }
}
