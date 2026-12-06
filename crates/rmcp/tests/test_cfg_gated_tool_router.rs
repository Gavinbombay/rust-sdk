#![cfg(not(feature = "local"))]
// A `#[cfg]` on a tool method removes the method and its `_tool_attr` helper.
// The router has to drop that registration with them (rust-sdk#1528).

use rmcp::{ServerHandler, tool, tool_router};

struct Example;

#[tool_router]
impl Example {
    #[tool]
    async fn available(&self) -> String {
        "available".to_owned()
    }

    #[cfg(any())]
    #[tool]
    async fn optional(&self) -> String {
        "optional".to_owned()
    }

    #[tool]
    #[cfg(any())]
    async fn cfg_after_tool(&self) -> String {
        "after".to_owned()
    }

    #[cfg(not(any()))]
    #[cfg(any())]
    #[tool]
    async fn stacked_off(&self) -> String {
        "stacked".to_owned()
    }

    #[cfg_attr(not(any()), cfg(any()))]
    #[tool]
    async fn attr_off(&self) -> String {
        "attr".to_owned()
    }
}

struct Enabled;

#[tool_router]
impl Enabled {
    #[cfg(not(any()))]
    #[tool]
    async fn kept(&self) -> String {
        "kept".to_owned()
    }

    #[cfg_attr(not(any()), cfg(not(any())))]
    #[tool]
    async fn attr_kept(&self) -> String {
        "attr-kept".to_owned()
    }
}

struct OnlyDisabled;

#[tool_router]
impl OnlyDisabled {
    #[cfg(any())]
    #[tool]
    async fn gone(&self) -> String {
        "gone".to_owned()
    }
}

#[derive(Debug, Clone)]
struct WithHandler;

#[tool_router(server_handler)]
impl WithHandler {
    #[tool]
    fn available(&self) -> String {
        "available".to_owned()
    }

    #[cfg(any())]
    #[tool]
    fn optional(&self) -> String {
        "optional".to_owned()
    }
}

#[test]
fn disabled_cfg_is_omitted_from_the_router() {
    let tools = Example::tool_router().list_all();
    assert_eq!(tools.len(), 1);
    assert_eq!(tools[0].name, "available");
}

#[test]
fn enabled_cfg_stays_on_the_router() {
    let tools = Enabled::tool_router().list_all();
    assert_eq!(tools.len(), 2);
    assert_eq!(tools[0].name, "attr_kept");
    assert_eq!(tools[1].name, "kept");
}

#[test]
fn router_with_only_disabled_tools_is_empty() {
    assert!(OnlyDisabled::tool_router().list_all().is_empty());
}

#[test]
fn server_handler_skips_cfg_disabled_tools() {
    let info = WithHandler.get_info();
    assert!(info.capabilities.tools.is_some());
    let tools = WithHandler::tool_router().list_all();
    assert_eq!(tools.len(), 1);
    assert_eq!(tools[0].name, "available");
}
