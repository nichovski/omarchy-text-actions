use text_actions_core::{
    config::{self, Config, Model},
    transfer,
};
fn local() -> Config {
    Config {
        models: vec![Model {
            id: "one".into(),
            model: "chat".into(),
            kind: "openai".into(),
            base_url: "https://example.test".into(),
            api_key: "test-literal".into(),
            api_key_env: "TEST_KEY".into(),
            key_command: "test-command".into(),
            ..Model::default()
        }],
        default_model: "one".into(),
        shortcut: "Alt+F8".into(),
        ..Config::default()
    }
}
#[test]
fn stripping_and_include_keys_preserve_references_and_shortcut() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("export.json");
    transfer::export(&local(), &path, false).unwrap();
    let c = config::load(&path).unwrap();
    assert!(c.models[0].api_key.is_empty());
    assert_eq!(c.models[0].api_key_env, "TEST_KEY");
    assert_eq!(c.models[0].key_command, "test-command");
    assert_eq!(c.shortcut, "Alt+F8");
    transfer::export(&local(), &path, true).unwrap();
    assert_eq!(
        config::load(&path).unwrap().models[0].api_key,
        "test-literal"
    );
}
#[test]
fn missing_and_empty_keys_retain_local_and_ids_repaired() {
    for key in ["", ",\"apiKey\":\"\""] {
        let raw = format!(
            r#"{{"models":[{{"id":"one","type":"openai","model":"chat","baseUrl":"https://example.test"{key}}}],"defaultModel":"gone","fallbackModel":"gone","shortcut":"Ctrl+F7","future":42}}"#
        );
        let c = transfer::replacement(&raw, &local()).unwrap();
        assert_eq!(c.models[0].api_key, "test-literal");
        assert_eq!(c.default_model, "one");
        assert_eq!(c.fallback_model, "");
        assert_eq!(c.shortcut, "Ctrl+F7");
        assert_eq!(c.extra["future"], 42);
    }
}
#[test]
fn import_is_validated_before_backup_and_replacement() {
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("config.json");
    let source = dir.path().join("import.json");
    config::save(&config, &local()).unwrap();
    std::fs::write(&source, "{broken").unwrap();
    assert!(transfer::import(&config, &source).is_err());
    assert!(!dir.path().join("config.json.bak").exists());
    assert_eq!(
        config::load(&config).unwrap().models[0].api_key,
        "test-literal"
    );
    transfer::export(&local(), &source, false).unwrap();
    transfer::import(&config, &source).unwrap();
    assert_eq!(
        config::load(&dir.path().join("config.json.bak"))
            .unwrap()
            .models[0]
            .api_key,
        "test-literal"
    );
    assert_eq!(
        config::load(&config).unwrap().models[0].api_key,
        "test-literal"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(dir.path().join("config.json.bak"))
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o600
        );
    }
}
#[test]
fn invalid_shapes_and_duplicate_ids_rejected() {
    for raw in [
        "[]",
        "{}",
        r#"{"models":[{}]}"#,
        r#"{"models":"oops"}"#,
        r#"{"models":[{"id":"one"},{"id":"one"}]}"#,
    ] {
        assert!(transfer::replacement(raw, &local()).is_err());
    }
}
#[test]
fn model_unknown_fields_round_trip() {
    let mut c = local();
    c.models[0]
        .extra
        .insert("future".into(), serde_json::json!([1, 2]));
    let imported =
        transfer::replacement(&serde_json::to_string(&c).unwrap(), &Config::default()).unwrap();
    assert_eq!(imported.models[0].extra, c.models[0].extra);
}
