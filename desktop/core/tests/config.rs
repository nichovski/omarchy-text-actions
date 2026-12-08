use text_actions_core::config::{self, Config, Model};
#[test]
fn old_shape_migration_preserves_unknown_fields() {
    let config = config::parse(r#"{"provider":"azure","providers":{"azure":{"model":"gpt","endpoint":"https://example.test","deployment":"chat","keyCommand":"key-tool"}},"future":42}"#).unwrap();
    assert_eq!(config.version, 2);
    assert_eq!(config.default_model, "azure");
    assert_eq!(config.models[0].kind, "azure");
    assert_eq!(config.models[0].key_command, "key-tool");
    assert_eq!(config.extra["future"], 42);
}
#[test]
fn defaults_and_platform_shortcuts() {
    assert_eq!(Config::default().version, 2);
    assert_eq!(config::default_shortcut("linux"), "Super+Alt+A");
    assert_eq!(config::default_shortcut("windows"), "Ctrl+Alt+A");
    assert_eq!(config::default_shortcut("macos"), "Cmd+Alt+A");
    let mut config = Config {
        shortcut: "Ctrl+Shift+F8".into(),
        ..Config::default()
    };
    assert_eq!(config.shortcut(), "Ctrl+Shift+F8");
    config.shortcut = String::new();
    assert_eq!(
        config.shortcut(),
        config::default_shortcut(std::env::consts::OS)
    );
}
#[test]
fn empty_model_id_is_generated_and_delete_repairs_references() {
    let mut config = Config::default();
    let m = Model {
        label: "My Model!".into(),
        model: "gpt".into(),
        base_url: "https://example.test/v1".into(),
        ..Model::default()
    };
    config.save_model(m).unwrap();
    assert_eq!(config.models[0].id, "my-model");
    assert_eq!(config.default_model, "my-model");
    config.fallback_model = "my-model".into();
    config.delete_model("my-model");
    assert!(config.models.is_empty());
    assert!(config.default_model.is_empty());
    assert!(config.fallback_model.is_empty());
}
#[test]
fn validation_and_upsert() {
    let mut c = Config::default();
    assert!(c.save_model(Model::default()).is_err());
    let mut m = Model {
        id: "one".into(),
        model: "chat".into(),
        kind: "azure".into(),
        endpoint: "https://example.test".into(),
        deployment: "chat".into(),
        ..Model::default()
    };
    c.save_model(m.clone()).unwrap();
    m.label = "Updated".into();
    c.save_model(m.clone()).unwrap();
    assert_eq!(c.models.len(), 1);
    assert_eq!(c.models[0].label, "Updated");
    m.endpoint = "file:///etc/passwd".into();
    assert!(c.save_model(m).is_err());
}
#[test]
fn save_load_shortcut_unknown_fields_and_private_write() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.json");
    let mut c = Config {
        shortcut: "Ctrl+Shift+F8".into(),
        ..Config::default()
    };
    c.extra
        .insert("future".into(), serde_json::json!({"nested":true}));
    config::save(&path, &c).unwrap();
    let loaded = config::load(&path).unwrap();
    assert_eq!(loaded.shortcut, c.shortcut);
    assert_eq!(loaded.extra, c.extra);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(path).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
}
#[test]
fn directories_are_refused_and_config_symlinks_are_replaced() {
    let dir = tempfile::tempdir().unwrap();
    assert!(config::save(dir.path(), &Config::default()).is_err());
    #[cfg(unix)]
    {
        let link = dir.path().join("link");
        let target = dir.path().join("target");
        std::fs::write(&target, "original target").unwrap();
        std::os::unix::fs::symlink(&target, &link).unwrap();
        config::save(&link, &Config::default()).unwrap();
        assert!(!std::fs::symlink_metadata(&link)
            .unwrap()
            .file_type()
            .is_symlink());
        assert_eq!(std::fs::read_to_string(target).unwrap(), "original target");
        assert_eq!(config::load(&link).unwrap().version, 2);
    }
}
#[test]
fn null_string_fields_load_as_empty() {
    let config = config::parse(r#"{"models":[{"id":"one","type":null,"label":null,"model":null,"baseUrl":null,"endpoint":null,"deployment":null,"apiVersion":null,"apiKey":null,"apiKeyEnv":null,"keyCommand":null}],"defaultModel":null,"fallbackModel":null,"profile":null,"shortcut":null}"#).unwrap();
    let model = &config.models[0];
    assert!(model.kind.is_empty() && model.label.is_empty() && model.api_key.is_empty());
    assert!(model.base_url.is_empty() && model.endpoint.is_empty() && model.key_command.is_empty());
    assert!(config.profile.is_empty() && config.shortcut.is_empty());
    assert_eq!(config.default_model, "one");
}
