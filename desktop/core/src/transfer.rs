use crate::{
    config::{self, Config},
    Result,
};
use std::path::{Path, PathBuf};

pub fn default_path() -> Result<PathBuf> {
    Ok(PathBuf::from(
        std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
            .ok_or_else(|| anyhow::anyhow!("Home directory unavailable"))?,
    )
    .join("text-actions-settings.json"))
}
pub fn export(config: &Config, path: &Path, include_keys: bool) -> Result<()> {
    if let Ok(meta) = std::fs::symlink_metadata(path) {
        anyhow::ensure!(
            meta.is_file() && !meta.file_type().is_symlink(),
            "Refusing unsafe export target"
        );
    }
    config::save(
        path,
        &if include_keys {
            config.clone()
        } else {
            config.redacted()
        },
    )
}
pub fn replacement(raw: &str, local: &Config) -> Result<Config> {
    let value: serde_json::Value = serde_json::from_str(raw)?;
    anyhow::ensure!(
        value.is_object() && value["models"].is_array(),
        "Not a Text Actions settings file"
    );
    let mut incoming: Config = serde_json::from_value(value)?;
    let mut ids = std::collections::HashSet::new();
    for model in &mut incoming.models {
        anyhow::ensure!(
            !model.id.is_empty() && ids.insert(model.id.clone()),
            "Missing or duplicate model id"
        );
        if model.api_key.is_empty() {
            if let Some(old) = local.models.iter().find(|m| m.id == model.id) {
                model.api_key.clone_from(&old.api_key);
            }
        }
    }
    incoming.version = 2;
    incoming.repair_ids();
    Ok(incoming)
}
pub fn import(config_path: &Path, source: &Path) -> Result<Config> {
    let local = config::load(config_path)?;
    let incoming = replacement(&std::fs::read_to_string(source)?, &local)?;
    let backup = PathBuf::from(format!("{}.bak", config_path.display()));
    config::save(&backup, &local)?;
    config::save(config_path, &incoming)?;
    Ok(incoming)
}
