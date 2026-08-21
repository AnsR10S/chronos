use crate::parser::ast::{AstNode, Operator};
use crate::executor::command;
use crate::executor::pipeline;

pub fn execute_node(node: &AstNode, is_background: bool) -> (bool, bool) {
    match node {
        AstNode::SimpleCommand(cmd) => {
            command::execute_simple(cmd, is_background)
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
            pipeline::execute_pipeline(cmds, is_background)
        }
    }
}
