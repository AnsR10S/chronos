use crate::parser::ast::AstNode;
use crate::chronos::risk::analyzer::RiskAssessment;
use crate::chronos::state::tracker::FsTarget;

pub struct ExecutionContext {
    pub command_line: String,
    pub ast: AstNode,
    pub risk: RiskAssessment,
    pub targets: Vec<FsTarget>,
    pub is_meta_command: bool,
}
