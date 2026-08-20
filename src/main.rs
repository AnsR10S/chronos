pub mod chronos;
pub mod executor;
pub mod lexer;
pub mod parser;
pub mod shell;

#[allow(unused_imports)]
use std::io::{self, Write};

fn main() {
    dotenv::dotenv().ok();

    // Trap SIGINT so Ctrl+C does not kill the shell itself.
    // The OS broadcasts the signal to the foreground process group, so any
    // running child process will still receive and act on it; child.wait()
    // in process.rs will then return normally once the child exits.
    ctrlc::set_handler(move || {}).expect("Error setting Ctrl+C handler");

    crate::chronos::ai::client::warm_up_connection();

    crate::chronos::transaction::manager::recover_crashed_transactions();

    shell::repl::start();
}
