use std::io::{self, Write};
use crate::chronos::risk::analyzer::RiskLevel;
use crate::chronos::middleware::context::ExecutionContext;

pub enum Decision {
    Allow,
    Block,
    Escalate,
}

pub fn evaluate(ctx: &ExecutionContext) -> Decision {
    if ctx.is_meta_command {
        return Decision::Allow;
    }

    let needs_ai = ctx.risk.level == RiskLevel::Unknown || ctx.risk.level == RiskLevel::VeryHigh;
    if !needs_ai {
        return Decision::Allow;
    }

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

    let rt = crate::chronos::ai::client::ASYNC_RUNTIME
        .get_or_init(|| tokio::runtime::Runtime::new().unwrap());
    let ai_result = rt.block_on(crate::chronos::ai::client::analyze_command(
        &ctx.command_line,
        &ctx.risk,
        &ctx.targets,
    ));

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
                return Decision::Block;
            }

            if ai_response.recommendation == crate::chronos::ai::client::AIRecommendation::Escalate
                || ctx.risk.level == RiskLevel::VeryHigh
            {
                Decision::Escalate
            } else {
                Decision::Allow
            }
        }
        Err(e) => {
            println!("[CHRONOS] \x1b[31m⚠ AI Analysis Failed (Timeout/Network): {}\x1b[0m", e);

            if ctx.risk.level == RiskLevel::VeryHigh {
                println!("[CHRONOS] \x1b[31mPOLICY: Fail-Closed. Very High risk commands are blocked when AI is unavailable.\x1b[0m");
                Decision::Block
            } else {
                Decision::Escalate
            }
        }
    }
}
