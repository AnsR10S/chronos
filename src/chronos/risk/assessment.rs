use serde::{Serialize, Deserialize};

#[derive(Debug, PartialEq, Eq, PartialOrd, Ord, Clone, Serialize, Deserialize)]
pub enum RiskLevel {
    Safe,
    ShellStateChange,
    StateChanging,
    Destructive,
    VeryHigh,
    Unknown,
}

#[derive(Debug, PartialEq, Clone, Serialize, Deserialize)]
pub enum RiskReason {
    ReadOnlyCommand,
    ShellStateCommand,
    StateAlteringCommand,
    DestructiveCommand,
    UnknownCommand,
    RecursiveFlag,
    ForceFlag,
    WildcardTarget,
    RootDirectoryTarget,
    FileOverwrite,
    FileAppend,
    StderrRedirect,
    NetworkCommand,
}

#[derive(Debug, PartialEq, Clone, Serialize, Deserialize)]
pub enum Effect {
    ReadOnly,
    ShellStateChange,
    FilesystemCreate,
    FilesystemModify,
    FilesystemDelete,
    ProcessSpawn,
    NetworkActivity,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RiskAssessment {
    pub level: RiskLevel,
    pub score: u8,
    pub reasons: Vec<RiskReason>,
    pub effects: Vec<Effect>,
    pub confidence: f32,
}
