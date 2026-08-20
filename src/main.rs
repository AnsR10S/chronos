pub mod chronos;
pub mod executor;
pub mod lexer;
pub mod parser;
pub mod shell;

#[allow(unused_imports)]
use std::io::{self, Write};

fn main() {
    dotenv::dotenv().ok();

    ctrlc::set_handler(move || {}).expect("Error setting Ctrl+C handler");

    crate::chronos::ai::client::warm_up_connection();

    crate::chronos::transaction::manager::recover_crashed_transactions();

    shell::repl::start();
}
