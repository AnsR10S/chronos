use crate::parser::parser;
use crate::parser::ast::{AstNode, Operator, Redirect};
use crate::shell::builtins::{self, BuiltinStatus, BUILTINS};
use crate::executor::process;
use crate::executor::expand::expand_args;
use crate::chronos::risk::analyzer::{analyze_ast, RiskLevel};
use crate::chronos::state::tracker::{track_targets, FsTarget};
use crate::chronos::transaction::manager::{Transaction, TransactionStatus, record_transaction};
use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::process::Stdio;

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

// Returns (execution_success, should_exit).
fn execute_node(node: &AstNode, is_background: bool) -> (bool, bool) {
    match node {
        AstNode::SimpleCommand(cmd) => {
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
            if cmds.is_empty() { return (false, false); }
            if cmds.len() == 1 {
                return execute_node(&AstNode::SimpleCommand(cmds[0].clone()), is_background);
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

            // Reap all but the last; the last child's status is the pipeline's.
            let last = children.pop().unwrap();
            for mut c in children { let _ = c.wait(); }
            match last.wait_with_output() {
                Ok(out) => (out.status.success(), false),
                Err(e) => { eprintln!("pipeline wait: {}", e); (false, false) }
            }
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

pub fn execute(chunk: Vec<String>) -> bool {
    let command_line = chunk.join(" ");

    if let Some(mut parsed_node) = parser::parse_ast(chunk.clone()) {
        let mut is_background = false;

        // Check if the very last command in the tree ends with "&" and pop it.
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

        if !is_meta_command && (assessment.level == RiskLevel::Unknown || assessment.level == RiskLevel::VeryHigh) {
            let is_loading = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
            let loading_clone = is_loading.clone();

            let spinner = std::thread::spawn(move || {
                let frames = ['⠋', '⠙', '⠹', '⠸', '⠼', '⠴', '⠦', '⠧', '⠇', '⠏'];
                let mut i = 0;
                while loading_clone.load(std::sync::atomic::Ordering::Relaxed) {
                    print!("\r[CHRONOS] \x1b[35mConsulting AI Semantic Layer... {}\x1b[0m", frames[i]);
                    let _ = io::stdout().flush();
                    i = (i + 1) % frames.len();
                    std::thread::sleep(std::time::Duration::from_millis(80));
                }
                print!("\r\x1b[2K");
                let _ = io::stdout().flush();
            });

            let rt = crate::chronos::ai::client::ASYNC_RUNTIME.get_or_init(|| tokio::runtime::Runtime::new().unwrap());
            let ai_result = rt.block_on(crate::chronos::ai::client::analyze_command(&command_line, &assessment, &targets));

            is_loading.store(false, std::sync::atomic::Ordering::Relaxed);
            let _ = spinner.join();

            match ai_result {
                Ok(ai_response) => {
                    println!("\n┌──────────────── \x1b[1mAI SEMANTIC ANALYSIS\x1b[0m ────────────────┐");
                    println!("│ \x1b[36mIntent:\x1b[0m {}", ai_response.intent);
                    println!("│ \x1b[36mExplanation:\x1b[0m {}", ai_response.explanation);
                    println!("│ \x1b[36mRecommendation:\x1b[0m {:?}", ai_response.recommendation);
                    println!("└──────────────────────────────────────────────────────┘\n");

                    if ai_response.recommendation == crate::chronos::ai::client::AIRecommendation::Block {
                        println!("[CHRONOS] \x1b[31mCommand blocked by AI Semantic Layer recommendation.\x1b[0m");
                        return false;
                    }

                    if ai_response.recommendation == crate::chronos::ai::client::AIRecommendation::Escalate
                        || assessment.level == RiskLevel::VeryHigh
                    {
                        print!("[CHRONOS] \x1b[33mAI Escalate / Very High Risk. Proceed with execution? [y/N]: \x1b[0m");
                        let _ = io::stdout().flush();
                        let mut input = String::new();
                        io::stdin().read_line(&mut input).unwrap();

                        if !input.trim().eq_ignore_ascii_case("y") {
                            println!("[CHRONOS] Command blocked by user.");
                            return false;
                        }
                    }
                }
                Err(e) => {
                    println!("[CHRONOS] \x1b[31m⚠ AI Analysis Failed (Timeout/Network): {}\x1b[0m", e);

                    if assessment.level == RiskLevel::VeryHigh {
                        println!("[CHRONOS] \x1b[31mPOLICY: Fail-Closed. Very High risk commands are blocked when AI is unavailable.\x1b[0m");
                        return false;
                    } else {
                        print!("[CHRONOS] \x1b[33mPOLICY: Escalate. Unknown command with no AI guidance. Proceed? [y/N]: \x1b[0m");
                        let _ = io::stdout().flush();
                        let mut input = String::new();
                        io::stdin().read_line(&mut input).unwrap();
                        if !input.trim().eq_ignore_ascii_case("y") {
                            println!("[CHRONOS] Command blocked by user.");
                            return false;
                        }
                    }
                }
            }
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
