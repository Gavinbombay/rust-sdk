#![cfg(not(feature = "local"))]
// A `#[cfg]` on a prompt method removes the method and its `_prompt_attr` helper.
// The router has to drop that registration with them (rust-sdk#1528).

use rmcp::{model::PromptMessage, prompt, prompt_router};

struct Example;

#[prompt_router]
impl Example {
    #[prompt]
    async fn available_prompt(&self) -> Vec<PromptMessage> {
        vec![]
    }

    #[cfg(any())]
    #[prompt]
    async fn optional_prompt(&self) -> Vec<PromptMessage> {
        vec![]
    }

    #[prompt]
    #[cfg(any())]
    async fn cfg_after_prompt(&self) -> Vec<PromptMessage> {
        vec![]
    }

    #[cfg(not(any()))]
    #[cfg(any())]
    #[prompt]
    async fn stacked_off(&self) -> Vec<PromptMessage> {
        vec![]
    }

    #[cfg_attr(not(any()), cfg(any()))]
    #[prompt]
    async fn attr_off(&self) -> Vec<PromptMessage> {
        vec![]
    }
}

struct Enabled;

#[prompt_router]
impl Enabled {
    #[cfg(not(any()))]
    #[prompt]
    async fn kept_prompt(&self) -> Vec<PromptMessage> {
        vec![]
    }

    #[cfg_attr(not(any()), cfg(not(any())))]
    #[prompt]
    async fn attr_kept_prompt(&self) -> Vec<PromptMessage> {
        vec![]
    }
}

struct OnlyDisabled;

#[prompt_router]
impl OnlyDisabled {
    #[cfg(any())]
    #[prompt]
    async fn gone_prompt(&self) -> Vec<PromptMessage> {
        vec![]
    }
}

#[test]
fn disabled_cfg_is_omitted_from_the_router() {
    let prompts = Example::prompt_router().list_all();
    assert_eq!(prompts.len(), 1);
    assert_eq!(prompts[0].name, "available_prompt");
}

#[test]
fn enabled_cfg_stays_on_the_router() {
    let prompts = Enabled::prompt_router().list_all();
    assert_eq!(prompts.len(), 2);
    assert_eq!(prompts[0].name, "attr_kept_prompt");
    assert_eq!(prompts[1].name, "kept_prompt");
}

#[test]
fn router_with_only_disabled_prompts_is_empty() {
    assert!(OnlyDisabled::prompt_router().list_all().is_empty());
}
