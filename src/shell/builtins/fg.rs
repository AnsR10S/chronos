use crate::parser::ast::Redirect;
use crate::shell::builtins::BuiltinStatus;
use crate::shell::state::jobs;

pub fn execute(args: &[String], _stdout: &Redirect) -> BuiltinStatus {
    let job_id = match args.first() {
        None => {
            eprintln!("fg: usage: fg <job_id>");
            return BuiltinStatus::Handled;
        }
        Some(s) => match s.parse::<usize>() {
            Ok(id) => id,
            Err(_) => {
                eprintln!("fg: invalid job id: {}", s);
                return BuiltinStatus::Handled;
            }
        },
    };

    match jobs::take_job(job_id) {
        None => {
            eprintln!("fg: job not found: {}", job_id);
        }
        Some(mut child) => {
            println!("fg: resuming job {} (pid {})", job_id, child.id());

            match child.wait() {
                Ok(status) => {
                    if !status.success() {
                        if let Some(code) = status.code() {
                            eprintln!("fg: job {} exited with status {}", job_id, code);
                        }
                    }
                }
                Err(e) => {
                    eprintln!("fg: wait error: {}", e);
                }
            }
        }
    }

    BuiltinStatus::Handled
}
