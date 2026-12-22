use resona_cli::{Outcome, run};
use std::{
    env,
    io::{self, Write},
    process::ExitCode,
};

fn main() -> ExitCode {
    let args: Vec<_> = env::args().skip(1).collect();
    match run(&args) {
        Outcome::Data { stdout, error } => {
            if io::stdout().write_all(stdout.as_bytes()).is_err() || error {
                ExitCode::FAILURE
            } else {
                ExitCode::SUCCESS
            }
        }
        Outcome::Usage => {
            eprintln!("node cli.cjs search \"query\" [limit]\nnode cli.cjs get ID [offset]");
            ExitCode::from(2)
        }
        Outcome::Unavailable => {
            eprintln!("Open Resona and enable local CLI access under Settings → Analysis.");
            ExitCode::FAILURE
        }
    }
}
