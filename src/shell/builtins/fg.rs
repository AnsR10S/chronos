use crate::parser::ast::Redirect;
use crate::shell::builtins::BuiltinStatus;
use crate::shell::state::jobs;

pub fn execute(args: &[String], _stdout: &Redirect) -> BuiltinStatus {
    // Parse and validate the job ID argument.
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

    // take_job removes the job from the registry and returns the Child handle.
    // The registry lock is dropped before we call child.wait(), satisfying the
    // thread-safety directive.
    match jobs::take_job(job_id) {
        None => {
            eprintln!("fg: job not found: {}", job_id);
        }
        Some(mut child) => {
            // Mirror the behaviour of real shells: print the command being
            // foregrounded so the user knows what is running.
            // We reconstruct a display string from the PID since we no longer
            // have the command string after take_job (Child doesn't carry it).
            // Instead we surface the PID — a minimal but correct approach.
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
