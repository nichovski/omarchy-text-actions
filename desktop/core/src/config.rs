use crate::Result;
use anyhow::{bail, Context};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};
use std::{
    io::Write,
    path::{Path, PathBuf},
};

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Model {
    #[serde(deserialize_with = "null_string")]
    pub id: String,
    #[serde(deserialize_with = "null_string")]
    pub label: String,
    #[serde(rename = "type", deserialize_with = "null_string")]
    pub kind: String,
    #[serde(deserialize_with = "null_string")]
    pub model: String,
    #[serde(deserialize_with = "null_string")]
    pub base_url: String,
    #[serde(deserialize_with = "null_string")]
    pub endpoint: String,
    #[serde(deserialize_with = "null_string")]
    pub deployment: String,
    #[serde(deserialize_with = "null_string")]
    pub api_version: String,
    #[serde(deserialize_with = "null_string")]
    pub api_key: String,
    #[serde(deserialize_with = "null_string")]
    pub api_key_env: String,
    #[serde(deserialize_with = "null_string")]
    pub key_command: String,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}
impl Model {
    pub fn normalize(&mut self) -> Result<()> {
        if self.kind.is_empty() {
            self.kind = "openai".into();
        }
        if self.label.is_empty() {
            self.label = self.model.clone();
        }
        if self.id.is_empty() {
            self.id = self
                .label
                .to_lowercase()
                .split(|c: char| !c.is_ascii_alphanumeric())
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join("-");
        }
        anyhow::ensure!(
            !self.id.is_empty() && !self.model.is_empty(),
            "Model needs a name and model"
        );
        let address = match self.kind.as_str() {
            "azure" => {
                anyhow::ensure!(!self.deployment.is_empty(), "Azure deployment is required");
                &self.endpoint
            }
            "openai" => &self.base_url,
            _ => bail!("Unknown provider type"),
        };
        let url = url::Url::parse(address).context("Provider URL is invalid")?;
        anyhow::ensure!(
            matches!(url.scheme(), "http" | "https") && url.host_str().is_some(),
            "Provider URL must be HTTP or HTTPS"
        );
        Ok(())
    }
    pub fn redacted(&self) -> Self {
        let mut model = self.clone();
        model.api_key.clear();
        model
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Config {
    pub version: u32,
    #[serde(deserialize_with = "null_string")]
    pub default_model: String,
    #[serde(deserialize_with = "null_string")]
    pub fallback_model: String,
    #[serde(deserialize_with = "null_string")]
    pub profile: String,
    #[serde(deserialize_with = "null_string")]
    pub shortcut: String,
    pub models: Vec<Model>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}
fn null_string<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> std::result::Result<String, D::Error> {
    Ok(Option::<String>::deserialize(deserializer)?.unwrap_or_default())
}
impl Default for Config {
    fn default() -> Self {
        Self {
            version: 2,
            default_model: String::new(),
            fallback_model: String::new(),
            profile: String::new(),
            shortcut: String::new(),
            models: vec![],
            extra: Map::new(),
        }
    }
}
pub fn default_shortcut(os: &str) -> &'static str {
    match os {
        "macos" => "Cmd+Alt+A",
        "windows" => "Ctrl+Alt+A",
        _ => "Super+Alt+A",
    }
}
impl Config {
    pub fn shortcut(&self) -> &str {
        if self.shortcut.is_empty() {
            default_shortcut(std::env::consts::OS)
        } else {
            &self.shortcut
        }
    }
    pub fn repair_ids(&mut self) {
        if !self.models.iter().any(|m| m.id == self.default_model) {
            self.default_model = self
                .models
                .first()
                .map(|m| m.id.clone())
                .unwrap_or_default();
        }
        if !self.models.iter().any(|m| m.id == self.fallback_model) {
            self.fallback_model.clear();
        }
    }
    pub fn select(&self, id: &str) -> Result<&Model> {
        let id = if id.is_empty() {
            &self.default_model
        } else {
            id
        };
        self.models
            .iter()
            .find(|m| m.id == id)
            .or_else(|| {
                if id.is_empty() {
                    self.models.first()
                } else {
                    None
                }
            })
            .context("No model configured. Open Settings to add one.")
    }
    pub fn save_model(&mut self, mut model: Model) -> Result<()> {
        model.normalize()?;
        if let Some(old) = self.models.iter_mut().find(|m| m.id == model.id) {
            for (key, value) in &old.extra {
                model
                    .extra
                    .entry(key.clone())
                    .or_insert_with(|| value.clone());
            }
            *old = model;
        } else {
            self.models.push(model);
        }
        self.repair_ids();
        Ok(())
    }
    pub fn delete_model(&mut self, id: &str) {
        self.models.retain(|m| m.id != id);
        self.repair_ids();
    }
    pub fn redacted(&self) -> Self {
        let mut config = self.clone();
        config.models = config.models.iter().map(Model::redacted).collect();
        config
    }
}

pub fn parse(raw: &str) -> Result<Config> {
    let mut value: Value = serde_json::from_str(raw)?;
    anyhow::ensure!(value.is_object(), "Settings must be an object");
    if value.get("models").is_none() {
        let provider = value["provider"]
            .as_str()
            .unwrap_or("openrouter")
            .to_string();
        let old = value["providers"][&provider].clone();
        let model = Model {
            id: provider.clone(),
            label: old["label"]
                .as_str()
                .or(old["model"].as_str())
                .unwrap_or(&provider)
                .into(),
            kind: if provider == "azure" {
                "azure"
            } else {
                "openai"
            }
            .into(),
            model: old["model"].as_str().unwrap_or_default().into(),
            base_url: old["baseUrl"].as_str().unwrap_or_default().into(),
            key_command: old["keyCommand"].as_str().unwrap_or_default().into(),
            endpoint: old["endpoint"].as_str().unwrap_or_default().into(),
            deployment: old["deployment"].as_str().unwrap_or_default().into(),
            api_version: old["apiVersion"].as_str().unwrap_or_default().into(),
            ..Model::default()
        };
        value["models"] = serde_json::to_value(vec![model])?;
        value["defaultModel"] = provider.into();
        value
            .as_object_mut()
            .context("Settings must be an object")?
            .remove("provider");
        value
            .as_object_mut()
            .context("Settings must be an object")?
            .remove("providers");
    }
    let mut config: Config = serde_json::from_value(value)?;
    config.version = 2;
    config.repair_ids();
    Ok(config)
}

pub fn path() -> Result<PathBuf> {
    if let Some(path) = std::env::var_os("TEXT_ACTIONS_CONFIG") {
        return Ok(path.into());
    }
    let home = std::env::var_os(if cfg!(windows) { "APPDATA" } else { "HOME" })
        .context("Home directory unavailable")?;
    Ok(PathBuf::from(home).join(if cfg!(windows) {
        "text-actions/config.json"
    } else {
        ".config/text-actions/config.json"
    }))
}
pub fn load(path: &Path) -> Result<Config> {
    match std::fs::read_to_string(path) {
        Ok(raw) => parse(&raw),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Config::default()),
        Err(e) => Err(e.into()),
    }
}
pub fn save(path: &Path, config: &Config) -> Result<()> {
    private_write(path, &serde_json::to_vec_pretty(config)?)
}

pub fn private_write(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Ok(meta) = std::fs::symlink_metadata(path) {
        anyhow::ensure!(
            meta.is_file() || meta.file_type().is_symlink(),
            "Refusing unsafe file target"
        );
    }
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    std::fs::create_dir_all(parent)?;
    let mut temp = tempfile::NamedTempFile::new_in(parent)?;
    protect(temp.path())?;
    temp.write_all(bytes)?;
    temp.as_file().sync_all()?;
    temp.persist(path).map_err(|e| e.error)?;
    Ok(())
}
#[cfg(unix)]
fn protect(path: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    Ok(())
}
#[cfg(windows)]
fn protect(path: &Path) -> Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::{
        Foundation::LocalFree,
        Security::{
            Authorization::ConvertStringSecurityDescriptorToSecurityDescriptorW, SetFileSecurityW,
            DACL_SECURITY_INFORMATION, PROTECTED_DACL_SECURITY_INFORMATION,
        },
    };
    let descriptor: Vec<u16> = "D:P(A;;FA;;;OW)\0".encode_utf16().collect();
    let name: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let mut security = std::ptr::null_mut();
    unsafe {
        anyhow::ensure!(
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                descriptor.as_ptr(),
                1,
                &mut security,
                std::ptr::null_mut()
            ) != 0,
            "Cannot create private file permissions"
        );
        let success = SetFileSecurityW(
            name.as_ptr(),
            DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
            security,
        );
        LocalFree(security);
        anyhow::ensure!(success != 0, "Cannot restrict file permissions");
    }
    Ok(())
}
