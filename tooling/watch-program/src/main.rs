//! The watch program's entry point.

use std::process::ExitCode;

fn main() -> ExitCode {
    let start = match std::env::current_dir() {
        Ok(start) => start,
        Err(e) => {
            eprintln!("watch-program: cannot read the working directory: {e}");
            return ExitCode::from(125);
        }
    };
    let args = std::env::args().skip(1);
    let var = |name: &str| std::env::var_os(name);
    let process = std::path::Path::new("/proc/self");
    let mut terminal = std::io::stderr();
    match watch_program::main_with(args, &start, var, process, &mut terminal) {
        Ok(status) => ExitCode::from(status),
        Err(e) => {
            eprintln!("watch-program: {e}");
            if let Some(source) = std::error::Error::source(&e) {
                eprintln!("watch-program: {source}");
            }
            ExitCode::from(e.status())
        }
    }
}
