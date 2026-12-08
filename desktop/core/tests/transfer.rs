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
        r#"{"models":[{"id":"one","type":"openai","model":"chat","baseUrl":"https://example.test"},{"id":"one","type":"openai","model":"chat","baseUrl":"https://example.test"}]}"#,
    ] {
        assert!(transfer::replacement(raw, &local()).is_err());
    }
}
#[test]
fn imports_keep_incomplete_models_and_unknown_provider_types() {
    let raw = r#"{"models":[{"id":"one","type":"custom-provider","baseUrl":"file:///not-an-http-url","model":null,"apiKey":null},{"id":"two","type":"azure","endpoint":"","deployment":null}] }"#;
    let imported = transfer::replacement(raw, &local()).unwrap();
    assert_eq!(imported.models[0].kind, "custom-provider");
    assert_eq!(imported.models[0].base_url, "file:///not-an-http-url");
    assert_eq!(imported.models[0].api_key, "test-literal");
    assert!(imported.models[0].model.is_empty());
    assert!(imported.models[1].endpoint.is_empty());
}
#[test]
fn export_refuses_directory_and_symlink_targets() {
    let dir = tempfile::tempdir().unwrap();
    assert!(transfer::export(&local(), dir.path(), false).is_err());
    #[cfg(unix)]
    {
        let target = dir.path().join("target");
        let link = dir.path().join("link");
        std::fs::write(&target, "untouched").unwrap();
        std::os::unix::fs::symlink(&target, &link).unwrap();
        assert!(transfer::export(&local(), &link, false).is_err());
        assert_eq!(std::fs::read_to_string(target).unwrap(), "untouched");
        assert!(std::fs::symlink_metadata(link)
            .unwrap()
            .file_type()
            .is_symlink());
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
#[test]
fn incomplete_import_survives_replacement_save_and_load() {
    let raw = r#"{"models":[{"id":"custom","type":"custom-provider","baseUrl":"file:///not-http","model":""},{"id":"azure","type":"azure","endpoint":"","deployment":""},{"id":"empty","baseUrl":""}]}"#;
    let replacement = transfer::replacement(raw, &Config::default()).unwrap();
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("config.json");
    config::save(&path, &replacement).unwrap();
    let loaded = config::load(&path).unwrap();
    assert_eq!(
        serde_json::to_value(&loaded).unwrap(),
        serde_json::to_value(&replacement).unwrap()
    );
    assert_eq!(loaded.models[0].kind, "custom-provider");
    assert_eq!(loaded.models[0].base_url, "file:///not-http");
    assert!(loaded.models[1].endpoint.is_empty());
    assert!(loaded.models[2].base_url.is_empty());
}
#[test]
fn import_requires_a_nonempty_model_id_as_the_engine_does() {
    let error = transfer::replacement(r#"{"models":[{}]}"#, &Config::default())
        .err()
        .unwrap();
    assert_eq!(error.to_string(), "Missing or duplicate model id");
}
