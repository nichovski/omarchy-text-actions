use crate::Result;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Variant {
    pub label: String,
    pub instruction: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Action {
    pub id: String,
    pub label: String,
    #[serde(default)]
    pub icon: String,
    pub prompt: String,
    #[serde(default)]
    pub profile: bool,
    #[serde(default = "one")]
    pub options: usize,
    #[serde(default = "replace")]
    pub output: String,
    #[serde(default)]
    pub variants: Vec<Variant>,
}
fn one() -> usize {
    1
}
fn replace() -> String {
    "replace".into()
}

pub fn load() -> Result<Vec<Action>> {
    let raw = match std::env::var_os("TEXT_ACTIONS_ACTIONS") {
        Some(path) => std::fs::read_to_string(path)?,
        None => include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../actions.json")).into(),
    };
    parse(&raw)
}
pub fn parse(raw: &str) -> Result<Vec<Action>> {
    let actions: Vec<Action> = serde_json::from_str(raw)?;
    let mut ids = std::collections::HashSet::new();
    for action in &actions {
        anyhow::ensure!(
            !action.id.is_empty() && !action.prompt.is_empty(),
            "Action needs an id and prompt"
        );
        anyhow::ensure!(ids.insert(&action.id), "Duplicate action id");
        anyhow::ensure!(action.options > 0, "Action options must be positive");
    }
    Ok(actions)
}
