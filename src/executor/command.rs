use crate::parser::ast::{Command, Redirect};
use crate::shell::builtins::{self, BuiltinStatus};
use crate::executor::process;
use std::fs::{File, OpenOptions};
use std::io::Write;

pub fn execute_simple(cmd: &Command, is_background: bool) -> (bool, bool) {
    match &cmd.stdout {
        Redirect::None => {}
        Redirect::Overwrite(path) => { let _ = File::create(path); }
        Redirect::Append(path) => { let _ = OpenOptions::new().create(true).append(true).open(path); }
    }
    match &cmd.stderr {
        Redirect::None => {}
        Redirect::Overwrite(path) => { let _ = File::create(path); }
        Redirect::Append(path) => { let _ = OpenOptions::new().create(true).append(true).open(path); }
    }

    let status = builtins::execute(&cmd.name, &cmd.args, &cmd.stdout);

    if status == BuiltinStatus::Exit {
        return (true, true);
    }

    if status == BuiltinStatus::NotHandled {
        if builtins::find_executable(&cmd.name).is_some() {
            let success = if is_background {
                process::run_background(&cmd.name, &cmd.args, &cmd.stdout, &cmd.stderr)
            } else {
                process::run_external(&cmd.name, &cmd.args, &cmd.stdout, &cmd.stderr)
            };
            return (success, false);
        } else {
            let error_msg = format!("{}: command not found\n", cmd.name);
            match &cmd.stderr {
                Redirect::None => eprint!("{}", error_msg),
                Redirect::Overwrite(path) => {
                    if let Ok(mut f) = File::create(path) { let _ = f.write_all(error_msg.as_bytes()); }
                }
                Redirect::Append(path) => {
                    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(path) { let _ = f.write_all(error_msg.as_bytes()); }
                }
            }
            return (false, false);
        }
    }

    (true, false)
}
