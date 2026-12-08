use serde_json::json;
use std::time::Duration;
use text_actions_core::{
    config::{Config, Model},
    input::Input,
    prompt::Request,
    provider::{self, Provider},
};
use wiremock::{
    matchers::{body_json, header, method, path, query_param},
    Mock, MockServer, ResponseTemplate,
};
fn model(base: &str) -> Model {
    Model {
        id: "one".into(),
        label: "Test".into(),
        kind: "openai".into(),
        model: "chat".into(),
        base_url: base.into(),
        api_key: "test-key".into(),
        ..Model::default()
    }
}
fn request() -> Request {
    Request {
        action: "".into(),
        instruction: "Improve".into(),
        input: Input::Text("Text".into()),
        model: "one".into(),
    }
}
fn config(m: Model) -> Config {
    Config {
        default_model: m.id.clone(),
        models: vec![m],
        ..Config::default()
    }
}
#[tokio::test]
async fn custom_provider_uses_openai_url_authentication_and_body() {
    let server = MockServer::start().await;
    let mut model = model(&format!("{}/v1", server.uri()));
    model.kind = "custom-provider".into();
    Mock::given(method("POST")).and(path("/v1/chat/completions")).and(header("authorization", "Bearer test-key"))
        .and(body_json(json!({"model":"chat","messages":[{"role":"system","content":"Apply this instruction to the text the user provides: Improve. Return only the resulting text, with no preamble, quotes or explanation."},{"role":"user","content":"Text"}]})))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"choices":[{"message":{"content":"Done"}}]}))).expect(1).mount(&server).await;
    assert_eq!(
        Provider::new()
            .unwrap()
            .run(&config(model), &[], &request())
            .await
            .unwrap()
            .text,
        "Done"
    );
}
#[tokio::test]
async fn openai_url_auth_and_exact_body() {
    let server = MockServer::start().await;
    let m = model(&format!("{}/v1/", server.uri()));
    Mock::given(method("POST")).and(path("/v1/chat/completions")).and(header("authorization", "Bearer test-key"))
        .and(body_json(json!({"model":"chat", "messages":[{"role":"system","content":"Apply this instruction to the text the user provides: Improve. Return only the resulting text, with no preamble, quotes or explanation."},{"role":"user","content":"Text"}]})))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"choices":[{"message":{"content":"Done"}}]}))).expect(1).mount(&server).await;
    assert_eq!(
        Provider::new()
            .unwrap()
            .run(&config(m), &[], &request())
            .await
            .unwrap()
            .text,
        "Done"
    );
}
#[tokio::test]
async fn azure_url_version_auth_and_no_model() {
    let server = MockServer::start().await;
    let mut m = model("");
    m.kind = "azure".into();
    m.endpoint = server.uri();
    m.deployment = "chat deployment".into();
    m.api_version = "2024-10-21".into();
    Mock::given(method("POST"))
        .and(path(
            "/openai/deployments/chat%20deployment/chat/completions",
        ))
        .and(query_param("api-version", "2024-10-21"))
        .and(header("api-key", "test-key"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({"choices":[{"message":{"content":"Done"}}]})),
        )
        .expect(1)
        .mount(&server)
        .await;
    Provider::new()
        .unwrap()
        .run(&config(m), &[], &request())
        .await
        .unwrap();
    let requests = server.received_requests().await.unwrap();
    let body: serde_json::Value = requests[0].body_json().unwrap();
    assert!(body.get("model").is_none());
}
#[tokio::test]
async fn key_priority_and_empty_configured_environment_is_error() {
    let mut m = model("https://example.test");
    m.api_key_env = "TEXT_ACTIONS_TEST_EMPTY_PROVIDER_KEY".into();
    m.key_command = "echo command-key".into();
    assert_eq!(provider::resolve_key(&m).await.unwrap(), "test-key");
    m.api_key.clear();
    std::env::set_var(&m.api_key_env, "");
    assert!(provider::resolve_key(&m).await.is_err());
    std::env::set_var(&m.api_key_env, "environment-key");
    assert_eq!(provider::resolve_key(&m).await.unwrap(), "environment-key");
    std::env::remove_var(&m.api_key_env);
    m.api_key_env.clear();
    assert_eq!(provider::resolve_key(&m).await.unwrap(), "command-key");
    m.key_command.clear();
    assert!(provider::resolve_key(&m).await.is_err());
}
#[tokio::test]
async fn timeout_http_and_empty_output_fail() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_delay(Duration::from_millis(100))
                .set_body_json(json!({"choices":[{"message":{"content":"Done"}}]})),
        )
        .mount(&server)
        .await;
    assert_eq!(provider::REQUEST_TIMEOUT, Duration::from_secs(120));
    let error = Provider::with_limits(Duration::from_millis(10), 100)
        .unwrap()
        .run(&config(model(&server.uri())), &[], &request())
        .await
        .unwrap_err();
    assert_eq!(error.to_string(), "Provider request timed out");
    server.reset().await;
    for status in [401, 500, 200] {
        Mock::given(method("POST"))
            .respond_with(ResponseTemplate::new(status).set_body_json(json!({})))
            .mount(&server)
            .await;
        assert!(Provider::new()
            .unwrap()
            .run(&config(model(&server.uri())), &[], &request())
            .await
            .is_err());
        server.reset().await;
    }
}
#[tokio::test]
async fn provider_errors_keep_actionable_details() {
    let server = MockServer::start().await;
    for status in [404, 200] {
        Mock::given(method("POST")).respond_with(ResponseTemplate::new(status).set_body_json(json!({"error":{"code":"DeploymentNotFound","message":"The configured deployment does not exist."}}))).mount(&server).await;
        let error = Provider::new()
            .unwrap()
            .run(&config(model(&server.uri())), &[], &request())
            .await
            .unwrap_err();
        let message = error.to_string();
        assert!(message.contains("DeploymentNotFound"));
        assert!(message.contains("The configured deployment does not exist."));
        server.reset().await;
    }
}
#[cfg(windows)]
#[tokio::test]
async fn windows_key_command_preserves_inner_quotes() {
    let mut model = model("");
    model.api_key.clear();
    model.key_command = "for %i in (\"command key\") do @echo %~i".into();
    assert_eq!(provider::resolve_key(&model).await.unwrap(), "command key");
}
#[tokio::test]
async fn response_and_result_caps() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({"choices":[{"message":{"content":"a".repeat(100_005)}}]})),
        )
        .mount(&server)
        .await;
    let c = config(model(&server.uri()));
    assert!(Provider::with_limits(Duration::from_secs(2), 30)
        .unwrap()
        .run(&c, &[], &request())
        .await
        .is_err());
    assert_eq!(
        Provider::new()
            .unwrap()
            .run(&c, &[], &request())
            .await
            .unwrap()
            .text
            .len(),
        100_000
    );
}
#[tokio::test]
async fn chunked_response_limit_is_enforced_without_content_length() {
    use std::{
        io::{Read, Write},
        net::TcpListener,
    };
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut bytes = [0; 8192];
        assert!(stream.read(&mut bytes).unwrap() > 0);
        stream.write_all(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nContent-Type: application/json\r\n\r\n20\r\n12345678901234567890123456789012\r\n20\r\n12345678901234567890123456789012\r\n0\r\n\r\n").unwrap();
    });
    let error = Provider::with_limits(Duration::from_secs(2), 40)
        .unwrap()
        .run(
            &config(model(&format!("http://{address}"))),
            &[],
            &request(),
        )
        .await
        .unwrap_err();
    assert!(error.to_string().contains("byte limit"));
    server.join().unwrap();
}
