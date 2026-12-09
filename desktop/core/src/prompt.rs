use crate::{actions::Action, input::Input, Result};
use serde::{Deserialize, Serialize};
pub const EXTRA_RULE: &str =
    "Return only the resulting text, with no preamble, quotes or explanation.";
pub const IMAGE_RULE: &str = "The text to work on is in the attached screenshot. If it shows a conversation thread, work on the last message and use the earlier messages as context.";

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Request {
    pub action: String,
    pub instruction: String,
    pub input: Input,
    pub model: String,
}
pub struct Prompt {
    pub system: String,
    pub user: String,
}
pub fn build(request: &Request, actions: &[Action], profile: &str) -> Result<Prompt> {
    request.input.validate()?;
    let mut system;
    if request.action.is_empty() {
        anyhow::ensure!(
            !request.instruction.is_empty(),
            "Custom instruction is required"
        );
        system = format!(
            "Apply this instruction to the text the user provides: {}.",
            request.instruction
        );
    } else {
        let action = actions
            .iter()
            .find(|a| a.id == request.action)
            .ok_or_else(|| anyhow::anyhow!("Unknown action"))?;
        system = action.prompt.clone();
        if action.profile {
            anyhow::ensure!(
                !profile.is_empty(),
                "This action needs your profile. Open Settings and fill in Profile."
            );
            system.push_str(&format!(
                "\n\nProfile of the person writing:\n{profile}\n\n"
            ));
            if request.input.is_image() {
                system.push_str("\n\nIf this person already appears in the screenshot, stay consistent with what they said.\n\n");
            }
        }
        if !request.instruction.is_empty() {
            system.push_str(&format!("\n\nExtra direction: {}\n\n", request.instruction));
        }
        if action.options > 1 {
            system.push_str(&format!("\n\nWrite {} different versions, each from a different angle. Separate them with a line that contains only ---. Do not number or label them.\n\n", action.options));
        }
    }
    system.push(' ');
    system.push_str(EXTRA_RULE);
    Ok(Prompt {
        system,
        user: match &request.input {
            Input::Text(text) => text.clone(),
            Input::Image(_) => IMAGE_RULE.into(),
        },
    })
}
