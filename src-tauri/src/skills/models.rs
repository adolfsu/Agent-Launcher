use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SkillMountStatus {
    NotInstalled,
    #[serde(rename = "linked")]
    LinkedJunction,
    Copied,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct SkillAgentTarget {
    pub agent_signature_id: String,
    pub agent_name: String,
    pub target_dir: String,
    pub is_agent_detected: bool,
    pub mount_status: SkillMountStatus,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct SkillSource {
    pub agent_signature_id: String,
    pub agent_name: String,
    pub path: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct SkillItem {
    pub id: String,
    pub name: String,
    pub description: String,
    pub path: String,
    pub is_central: bool,
    pub tags: Vec<String>,
    #[serde(default)]
    pub sources: Vec<SkillSource>,
    pub targets: Vec<SkillAgentTarget>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct SkillInjectResult {
    pub skill_id: String,
    pub agent_signature_id: String,
    pub success: bool,
    pub message: String,
}
