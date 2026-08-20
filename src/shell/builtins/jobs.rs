use crate::parser::ast::Redirect;
use crate::shell::builtins::{print_output, BuiltinStatus};
use crate::shell::state::jobs;

pub fn execute(_args: &[String], stdout: &Redirect) -> BuiltinStatus {
    let snapshot = jobs::get_all_jobs();

    if snapshot.is_empty() {
        print_output("No active jobs.\n", stdout);
        return BuiltinStatus::Handled;
    }

    // Header
    let header = format!("{:<6} {:<8} {:<10} {}\n", "[ID]", "PID", "STATUS", "COMMAND");
    let separator = format!("{}\n", "-".repeat(header.trim_end_matches('\n').len()));
    print_output(&header, stdout);
    print_output(&separator, stdout);

    for (id, pid, command) in &snapshot {
        let display_cmd = command.trim_end_matches(" &");
        let row = format!("{:<6} {:<8} {:<10} {}\n", format!("[{}]", id), pid, "Running", display_cmd);
        print_output(&row, stdout);
    }

    BuiltinStatus::Handled
}
