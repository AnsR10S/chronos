use crate::parser::ast::AstNode;
use crate::chronos::state::tracker::{track_targets, FsTarget};
use crate::executor::expand::expand_args;

pub fn expand_ast_args(node: &mut AstNode) {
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

pub fn track_ast_targets(node: &AstNode) -> Vec<FsTarget> {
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

pub fn ast_last_cmd_name(node: &AstNode) -> Option<&str> {
    match node {
        AstNode::SimpleCommand(cmd) => Some(&cmd.name),
        AstNode::Pipeline(cmds) => cmds.last().map(|c| c.name.as_str()),
        AstNode::LogicalOp { right, .. } => ast_last_cmd_name(right),
    }
}
