use serde_json::json;
use text_actions_core::{
    config::{Config, Model},
    input::Input,
    prompt::Request,
    provider::Provider,
};
use wiremock::{
    matchers::{method, path},
    Mock, MockServer, ResponseTemplate,
};
fn model(id: &str, base: &str) -> Model {
    Model {
        id: id.into(),
        label: id.into(),
        model: "chat".into(),
        kind: "openai".into(),
        base_url: format!("{base}/{id}"),
        api_key: "test-key".into(),
        ..Model::default()
    }
}
fn request() -> Request {
    Request {
        action: "".into(),
        instruction: "Improve".into(),
        input: Input::Text("Text".into()),
        model: "primary".into(),
    }
}
async fn setup(status: u16, error: &str) -> (MockServer, Config) {
    let server = MockServer::start().await;
    Mock::given(method("POST")).and(path("/primary/chat/completions")).respond_with(ResponseTemplate::new(status).set_body_json(json!({"error":{"code": error, "innererror":{"content_filter_result":{"violence":{"filtered":true,"severity":"low"}}}}}))).expect(1).mount(&server).await;
    let c = Config {
        models: vec![
            model("primary", &server.uri()),
            model("fallback", &server.uri()),
        ],
        fallback_model: "fallback".into(),
        ..Config::default()
    };
    (server, c)
}
#[tokio::test]
async fn prompt_filter_retries_once_and_reports_category() {
    let (server, c) = setup(400, "content_filter").await;
    Mock::given(method("POST"))
        .and(path("/fallback/chat/completions"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({"choices":[{"message":{"content":"Done"}}]})),
        )
        .expect(1)
        .mount(&server)
        .await;
    let result = Provider::new()
        .unwrap()
        .run(&c, &[], &request())
        .await
        .unwrap();
    assert_eq!(result.text, "Done");
    assert!(result.note.contains("violence: low"));
    assert!(result.note.contains("fallback answered"));
}
#[tokio::test]
async fn fallback_filter_does_not_retry_again() {
    let (server, c) = setup(400, "content_filter").await;
    Mock::given(method("POST"))
        .and(path("/fallback/chat/completions"))
        .respond_with(
            ResponseTemplate::new(400).set_body_json(json!({"error":{"code":"content_filter"}})),
        )
        .expect(1)
        .mount(&server)
        .await;
    assert!(Provider::new()
        .unwrap()
        .run(&c, &[], &request())
        .await
        .is_err());
    assert_eq!(server.received_requests().await.unwrap().len(), 2);
}
#[tokio::test]
async fn missing_or_same_model_prevents_retry() {
    for fallback in ["", "primary", "gone"] {
        let (server, mut c) = setup(400, "content_filter").await;
        c.fallback_model = fallback.into();
        assert!(Provider::new()
            .unwrap()
            .run(&c, &[], &request())
            .await
            .is_err());
        assert_eq!(server.received_requests().await.unwrap().len(), 1);
    }
}
#[tokio::test]
async fn unrelated_errors_and_output_filters_do_not_retry() {
    for code in [
        "invalid_api_key",
        "rate_limit_exceeded",
        "content_filter_output",
    ] {
        let (server, c) = setup(401, code).await;
        assert!(Provider::new()
            .unwrap()
            .run(&c, &[], &request())
            .await
            .is_err());
        assert_eq!(server.received_requests().await.unwrap().len(), 1);
    }
}
