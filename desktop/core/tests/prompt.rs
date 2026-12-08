use text_actions_core::{
    actions,
    input::Input,
    prompt::{self, Request, EXTRA_RULE},
};
fn request(action: &str, instruction: &str) -> Request {
    Request {
        action: action.into(),
        instruction: instruction.into(),
        input: Input::Text("the backups are must".into()),
        model: String::new(),
    }
}
#[test]
fn exact_action_prompt_and_user() {
    let actions = actions::load().unwrap();
    let prompt = prompt::build(&request("grammar", ""), &actions, "").unwrap();
    assert_eq!(prompt.system, format!("Fix grammar, spelling and punctuation in the text the user provides. Keep the wording otherwise unchanged. {EXTRA_RULE}"));
    assert_eq!(prompt.user, "the backups are must");
}
#[test]
fn exact_custom_instruction() {
    assert_eq!(
        prompt::build(&request("", "Be kind"), &[], "")
            .unwrap()
            .system,
        format!("Apply this instruction to the text the user provides: Be kind. {EXTRA_RULE}")
    );
    assert!(prompt::build(&request("", ""), &[], "").is_err());
}
#[test]
fn profile_variant_and_drafts_keep_engine_order() {
    let actions = actions::parse(
        r#"[{"id":"reply","label":"Reply","prompt":"Reply.","profile":true,"options":3}]"#,
    )
    .unwrap();
    assert!(prompt::build(&request("reply", "Warm"), &actions, "").is_err());
    assert_eq!(prompt::build(&request("reply", "Warm"), &actions, "Writer").unwrap().system, format!("Reply.\n\nProfile of the person writing:\nWriter\n\n\n\nExtra direction: Warm\n\n\n\nWrite 3 different versions, each from a different angle. Separate them with a line that contains only ---. Do not number or label them.\n\n {EXTRA_RULE}"));
    assert!(actions[0].profile);
}
#[test]
fn unknown_action_and_empty_input_fail() {
    assert!(prompt::build(&request("missing", ""), &[], "").is_err());
    let mut r = request("", "Shorten");
    r.input = Input::Text(String::new());
    assert!(prompt::build(&r, &[], "").is_err());
}
