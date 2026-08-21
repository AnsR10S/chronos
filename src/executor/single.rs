use crate::parser::parser;
use crate::parser::ast::{AstNode, Operator};
use crate::shell::builtins::{self, BUILTINS};
use crate::executor::expand::expand_args;
use crate::chronos::risk::analyzer::{analyze_ast, RiskLevel};
use crate::chronos::state::tracker::{track_targets, FsTarget};
use crate::chronos::transaction::manager::{Transaction, TransactionStatus, record_transaction};
use crate::chronos::middleware::context::ExecutionContext;
use crate::chronos::middleware::policy::{self, Decision};
use std::io::{self, Write};

pub fn is_builtin(cmd: &str) -> bool {
    BUILTINS.contains(&cmd)
}

pub fn capture_builtin(command: &str, args: &[String]) -> String {
    match command {
        "echo" => format!("{}\n", args.join(" ")),
        "pwd" => std::env::current_dir().ok().map(|d| format!("{}\n", d.display())).unwrap_or_default(),
        "type" => {
            if let Some(target) = args.get(0) {
                if is_builtin(target) {
                    format!("{} is a shell builtin\n", target)
                } else if let Some(path) = builtins::find_executable(target) {
                    format!("{} is {}\n", target, path)
                } else {
                    format!("{}: not found\n", target)
                }
            } else {
                String::new()
            }
        }
        "history" => {
            let registry = crate::shell::state::history::history_registry().lock().unwrap();
            let total = registry.len();
            let mut limit = total;

            if let Some(arg) = args.get(0) {
                if let Ok(n) = arg.parse::<usize>() {
                    limit = n;
                }
            }

            let start_idx = total.saturating_sub(limit);
            let mut out = String::new();
            for (i, cmd) in registry.iter().enumerate().skip(start_idx) {
                out.push_str(&format!("{:>5}  {}\n", i + 1, cmd));
            }
            out
        }
        _ => String::new()
    }
}

fn expand_ast_args(node: &mut AstNode) {
    match node {
        AstNode::SimpleCommand(cmd) => {
            cmd.args = expand_args(&cmd.args);
        }
        AstNode::Pipeline(cmds) => {
            for cmd in cmds.iter_mut() {
                cmd.args = expand_args(&cmd.args);
            }
        }
        AstNode::LogicalOp { left, right, .. } => {
            expand_ast_args(left);
            expand_ast_args(right);
        }
    }
}

fn track_ast_targets(node: &AstNode) -> Vec<FsTarget> {
    match node {
        AstNode::SimpleCommand(cmd) => track_targets(cmd),
        AstNode::Pipeline(cmds) => cmds.iter().flat_map(track_targets).collect(),
        AstNode::LogicalOp { left, right, .. } => {
            let mut v = track_ast_targets(left);
            v.extend(track_ast_targets(right));
            v
        }
    }
}

fn ast_last_cmd_name(node: &AstNode) -> Option<&str> {
    match node {
        AstNode::SimpleCommand(cmd) => Some(&cmd.name),
        AstNode::Pipeline(cmds) => cmds.last().map(|c| c.name.as_str()),
        AstNode::LogicalOp { right, .. } => ast_last_cmd_name(right),
    }
}

fn execute_node(node: &AstNode, is_background: bool) -> (bool, bool) {
    match node {
        AstNode::SimpleCommand(cmd) => {
            crate::executor::command::execute_simple(cmd, is_background)
        }
        AstNode::LogicalOp { left, op, right } => {
            let (left_ok, exit) = execute_node(left, is_background);
            if exit { return (left_ok, true); }

            let run_right = match op {
                Operator::And  => left_ok,
                Operator::Or   => !left_ok,
                Operator::Semi => true,
            };

            if run_right {
                execute_node(right, is_background)
            } else {
                (left_ok, false)
            }
        }
        AstNode::Pipeline(cmds) => {
            crate::executor::pipeline::execute_pipeline(cmds, is_background)
        }
    }
}

pub fn execute(chunk: Vec<String>) -> bool {
    let command_line = chunk.join(" ");

    if let Some(mut parsed_node) = parser::parse_ast(chunk.clone()) {
        let mut is_background = false;

        let needs_bg_strip = match &parsed_node {
            AstNode::SimpleCommand(cmd) => cmd.args.last().map(|s| s.as_str()) == Some("&"),
            AstNode::Pipeline(cmds) => cmds.last().and_then(|c| c.args.last()).map(|s| s.as_str()) == Some("&"),
            AstNode::LogicalOp { .. } => false,
        };
        if needs_bg_strip {
            is_background = true;
            match &mut parsed_node {
                AstNode::SimpleCommand(cmd) => { cmd.args.pop(); }
                AstNode::Pipeline(cmds) => { if let Some(last) = cmds.last_mut() { last.args.pop(); } }
                AstNode::LogicalOp { .. } => {}
            }
        }

        expand_ast_args(&mut parsed_node);

        let assessment = analyze_ast(&parsed_node);

        let risk_label = match assessment.level {
            RiskLevel::Safe            => "\x1b[32mSAFE\x1b[0m",
            RiskLevel::ShellStateChange => "\x1b[36mSHELL-STATE\x1b[0m",
            RiskLevel::StateChanging   => "\x1b[33mSTATE-CHANGING\x1b[0m",
            RiskLevel::Destructive     => "\x1b[31mDANGEROUS\x1b[0m",
            RiskLevel::VeryHigh        => "\x1b[1;31mVERY HIGH\x1b[0m",
            RiskLevel::Unknown         => "\x1b[35mUNKNOWN\x1b[0m",
        };

        let is_meta_command = ast_last_cmd_name(&parsed_node)
            .map(|n| matches!(n, "undo" | "redo" | "transactions" | "history" | "exit" | "purge"))
            .unwrap_or(false);

        if !is_meta_command {
            println!("[CHRONOS] Assessed Risk: {} (Score: {}, Confidence: {}%)",
                     risk_label,
                     assessment.score,
                     assessment.confidence * 100.0);
        }

        let mut targets = Vec::new();
        if assessment.level == RiskLevel::StateChanging
            || assessment.level == RiskLevel::Destructive
            || assessment.level == RiskLevel::VeryHigh
        {
            targets = track_ast_targets(&parsed_node);
            if !targets.is_empty() && !is_meta_command {
                println!("[CHRONOS] Tracking Filesystem Targets:");
                for target in &targets {
                    let status = if target.exists {
                        let kind = if target.is_dir { "Directory" } else { "File" };
                        let perms = if target.readonly { "Read-Only" } else { "Writable" };
                        format!("Exists ({} - {})", kind, perms)
                    } else {
                        "Does Not Exist".to_string()
                    };
                    println!("  -> {}: {}", target.path, status);
                }
            }
        }

        let ctx = ExecutionContext {
            command_line: command_line.clone(),
            ast: parsed_node.clone(),
            risk: assessment.clone(),
            targets: targets.clone(),
            is_meta_command,
        };

        match policy::evaluate(&ctx) {
            Decision::Block => {
                return false;
            }
            Decision::Escalate => {
                print!("[CHRONOS] \x1b[33mAI Escalate / Very High Risk. Proceed with execution? [y/N]: \x1b[0m");
                let _ = io::stdout().flush();
                let mut input = String::new();
                io::stdin().read_line(&mut input).unwrap();
                if !input.trim().eq_ignore_ascii_case("y") {
                    println!("[CHRONOS] Command blocked by user.");
                    return false;
                }
            }
            Decision::Allow => {}
        }

        let active_tx = if !is_meta_command {
            let mut tx = Transaction::new(command_line, chunk.clone(), assessment.clone(), targets);
            println!("[CHRONOS] Transaction Created: {}", tx.id);

            if assessment.level == RiskLevel::StateChanging
                || assessment.level == RiskLevel::Destructive
                || assessment.level == RiskLevel::VeryHigh
            {
                println!("[CHRONOS] Securing targets...");
                if let Err(e) = crate::chronos::transaction::snapshot::create_snapshot(&tx.id, &tx.targets) {
                    eprintln!("[CHRONOS] \x1b[31m⚠ CRITICAL: Failed to create snapshot: {}\x1b[0m", e);
                    tx.transition_to(TransactionStatus::Failed);
                    record_transaction(tx);
                    println!("[CHRONOS] \x1b[31mCommand aborted to preserve system safety.\x1b[0m");
                    return false;
                } else {
                    tx.transition_to(TransactionStatus::Prepared);
                    println!("[CHRONOS] Snapshot secured successfully.");
                }
            }

            tx.transition_to(TransactionStatus::Executing);
            Some(tx)
        } else {
            None
        };

        let (execution_success, should_exit) = execute_node(&parsed_node, is_background);

        if let Some(mut tx) = active_tx {
            if execution_success {
                tx.transition_to(TransactionStatus::Committed);
                println!("[CHRONOS] Transaction Committed.");
            } else {
                tx.transition_to(TransactionStatus::Failed);
                println!("[CHRONOS] \x1b[31mTransaction Failed (Execution returned non-zero status).\x1b[0m");
            }
            record_transaction(tx);
        }

        if should_exit {
            return true;
        }
    }
    false
}
