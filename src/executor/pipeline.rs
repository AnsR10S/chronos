use crate::parser::parser;
use crate::shell::builtins;
use crate::executor::single::{is_builtin, capture_builtin};
use std::io::Write;
use std::process::{Command, Stdio, Child};

pub fn execute(pipe_chunks: Vec<Vec<String>>) -> bool {
    let mut children: Vec<Child> = Vec::new();
    let mut previous_stdout: Option<std::process::ChildStdout> = None;
    let mut pending_builtin_out: Option<String> = None;

    let total_commands = pipe_chunks.len();

    for (i, chunk) in pipe_chunks.into_iter().enumerate() {
        let is_last = i == total_commands - 1;

        if let Some(parsed_cmd) = parser::parse(chunk) {

            if is_builtin(&parsed_cmd.name) {
                if !is_last {
                    pending_builtin_out = Some(capture_builtin(&parsed_cmd.name, &parsed_cmd.args));
                    previous_stdout = None;
                } else {
                    let _ = builtins::execute(&parsed_cmd.name, &parsed_cmd.args, &parsed_cmd.stdout);
                }
            } else {
                let mut cmd = Command::new(&parsed_cmd.name);
                cmd.args(&parsed_cmd.args);

                if let Some(prev_out) = previous_stdout.take() {
                    cmd.stdin(Stdio::from(prev_out));
                } else if pending_builtin_out.is_some() {
                    cmd.stdin(Stdio::piped());
                } else {
                    cmd.stdin(Stdio::inherit());
                }

                if is_last {
                    cmd.stdout(Stdio::inherit());
                } else {
                    cmd.stdout(Stdio::piped());
                }

                if let Ok(mut child) = cmd.spawn() {
                    if let Some(text) = pending_builtin_out.take() {
                        if let Some(mut stdin) = child.stdin.take() {
                            let _ = stdin.write_all(text.as_bytes());
                        }
                    }

                    if !is_last {
                        previous_stdout = child.stdout.take();
                    }
                    children.push(child);
                } else {
                    eprintln!("{}: command not found", parsed_cmd.name);
                    break;
                }
            }
        }
    }

    for mut child in children {
        let _ = child.wait();
    }

    false
}

use crate::parser::ast::Command as AstCommand;

pub fn execute_pipeline(cmds: &[AstCommand], is_background: bool) -> (bool, bool) {
    if cmds.is_empty() { return (false, false); }

    if cmds.len() == 1 {
        return crate::executor::command::execute_simple(&cmds[0], is_background);
    }

    let mut children: Vec<std::process::Child> = Vec::new();
    let mut prev_stdout: Option<std::process::ChildStdout> = None;

    for (i, cmd) in cmds.iter().enumerate() {
        let is_last = i == cmds.len() - 1;
        let mut proc = std::process::Command::new(&cmd.name);
        proc.args(&cmd.args);

        if let Some(pipe_in) = prev_stdout.take() {
            proc.stdin(Stdio::from(pipe_in));
        }

        if !is_last {
            proc.stdout(Stdio::piped());
        }

        match proc.spawn() {
            Ok(mut child) => {
                prev_stdout = child.stdout.take();
                children.push(child);
            }
            Err(e) => {
                eprintln!("{}: {}", cmd.name, e);
                for mut c in children { let _ = c.kill(); let _ = c.wait(); }
                return (false, false);
            }
        }
    }

    let last = children.pop().unwrap();
    for mut c in children { let _ = c.wait(); }
    match last.wait_with_output() {
        Ok(out) => (out.status.success(), false),
        Err(e) => { eprintln!("pipeline wait: {}", e); (false, false) }
    }
}
