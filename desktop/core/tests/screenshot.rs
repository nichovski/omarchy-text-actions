use serde_json::json;
use text_actions_core::{
    actions,
    config::{Config, Model},
    input::{self, Input},
    prompt::{self, Request},
    provider::{self, Provider},
};
use wiremock::{matchers::method, Mock, MockServer, ResponseTemplate};
fn png() -> Vec<u8> {
    let mut bytes = std::io::Cursor::new(Vec::new());
    image::RgbaImage::new(2, 2)
        .write_to(&mut bytes, image::ImageFormat::Png)
        .unwrap();
    bytes.into_inner()
}
#[test]
fn png_data_url_and_decoded_and_encoded_limits() {
    let input = Input::png(&png()).unwrap();
    input.validate().unwrap();
    let Input::Image(url) = input else {
        panic!("expected image")
    };
    assert!(url.starts_with("data:image/png;base64,"));
    assert!(Input::png(b"invalid").is_err());
    assert!(Input::png(&vec![0; input::MAX_IMAGE_BYTES + 1]).is_err());
    let image = image::RgbaImage::new(16001, 1);
    let mut bytes = std::io::Cursor::new(Vec::new());
    image.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
    assert!(Input::png(bytes.get_ref()).is_err());
    assert!(Input::Image("data:image/png;base64,!".into())
        .validate()
        .is_err());
    assert_eq!(
        Input::text("a".repeat(input::MAX_SELECTION_BYTES + 1)).unwrap(),
        Input::Text("a".repeat(input::MAX_SELECTION_BYTES))
    );
    let unicode = format!("{}é", "a".repeat(input::MAX_SELECTION_BYTES - 1));
    assert_eq!(
        Input::text(unicode).unwrap(),
        Input::Text("a".repeat(input::MAX_SELECTION_BYTES - 1))
    );
}
#[test]
fn screenshot_profile_wording_and_multimodal_body() {
    let actions =
        actions::parse(r#"[{"id":"reply","label":"Reply","prompt":"Reply.","profile":true}]"#)
            .unwrap();
    let request = Request {
        action: "reply".into(),
        instruction: "Warm".into(),
        input: Input::png(&png()).unwrap(),
        model: "".into(),
    };
    let prompt = prompt::build(&request, &actions, "Writer").unwrap();
    assert_eq!(prompt.user, prompt::IMAGE_RULE);
    assert!(prompt.system.contains(
        "If this person already appears in the screenshot, stay consistent with what they said."
    ));
    let body = provider::body(&Model::default(), &prompt, &request.input);
    assert_eq!(
        body["messages"][1]["content"][0]["text"],
        prompt::IMAGE_RULE
    );
    let Input::Image(url) = &request.input else {
        panic!("expected image")
    };
    assert_eq!(body["messages"][1]["content"][1]["image_url"]["url"], *url);
}
#[tokio::test]
async fn screenshots_never_retry_on_fallback() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(
            ResponseTemplate::new(400).set_body_json(json!({"error":{"code":"content_filter"}})),
        )
        .expect(1)
        .mount(&server)
        .await;
    let primary = Model {
        id: "primary".into(),
        kind: "openai".into(),
        model: "chat".into(),
        base_url: server.uri(),
        api_key: "test-key".into(),
        ..Model::default()
    };
    let mut fallback = primary.clone();
    fallback.id = "fallback".into();
    let c = Config {
        models: vec![primary, fallback],
        fallback_model: "fallback".into(),
        ..Config::default()
    };
    let r = Request {
        action: "".into(),
        instruction: "Read".into(),
        input: Input::png(&png()).unwrap(),
        model: "primary".into(),
    };
    let error = Provider::new().unwrap().run(&c, &[], &r).await.unwrap_err();
    assert!(error.to_string().contains("screenshot"));
}
