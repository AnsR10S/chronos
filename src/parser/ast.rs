#[derive(Debug, Clone)]
pub enum Redirect {
    None,
    Overwrite(String),
    Append(String),
}

#[derive(Debug, Clone)]
pub struct Command {
    pub name: String,
    pub args: Vec<String>,
    pub stdout: Redirect,
    pub stderr: Redirect,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Operator {
    And,  // &&
    Or,   // ||
    Semi, // ;
}

#[derive(Debug, Clone)]
pub enum AstNode {
    SimpleCommand(Command),
    Pipeline(Vec<Command>),
    LogicalOp {
        left:  Box<AstNode>,
        op:    Operator,
        right: Box<AstNode>,
    },
}
