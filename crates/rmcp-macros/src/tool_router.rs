//! Procedural macro implementation for `#[tool_router]` (see `lib.rs`).
//!
//! When `server_handler` is set, we emit a second `impl ServerHandler` item decorated with
//! `#[::rmcp::tool_handler]` so `tool_handler` expands in a later proc-macro pass—keeping all
//! tool dispatch and `get_info` logic in `tool_handler.rs` without duplicating it here.

use darling::{FromMeta, ast::NestedMeta};
use proc_macro2::TokenStream;
use quote::{ToTokens, format_ident, quote};
use syn::{Ident, ImplItem, ItemImpl, Visibility};

use crate::common::cfg_gate_attrs;

#[derive(FromMeta)]
#[darling(default)]
pub struct ToolRouterAttribute {
    pub router: Ident,
    pub vis: Option<Visibility>,
    /// When set, also emit `#[::rmcp::tool_handler]` on `impl ServerHandler for Self` so callers
    /// can skip a separate `#[tool_handler]` block (expanded in a later macro pass).
    pub server_handler: bool,
    /// When set, accept an impl block with no `#[tool]` fn instead of reporting an error.
    pub allow_empty: bool,
}

impl Default for ToolRouterAttribute {
    fn default() -> Self {
        Self {
            router: format_ident!("tool_router"),
            vis: None,
            server_handler: false,
            allow_empty: false,
        }
    }
}

pub fn tool_router(attr: TokenStream, input: TokenStream) -> syn::Result<TokenStream> {
    let attr_args = NestedMeta::parse_meta_list(attr)?;
    let ToolRouterAttribute {
        router,
        vis,
        server_handler,
        allow_empty,
    } = ToolRouterAttribute::from_list(&attr_args)?;
    let mut item_impl = syn::parse2::<ItemImpl>(input)?;
    // find all function marked with `#[rmcp::tool]`
    let tool_fns: Vec<_> = item_impl
        .items
        .iter()
        .filter_map(|item| {
            let syn::ImplItem::Fn(fn_item) = item else {
                return None;
            };
            let is_tool = fn_item.attrs.iter().any(|attr| {
                attr.path()
                    .segments
                    .last()
                    .is_some_and(|seg| seg.ident == "tool")
            });
            if !is_tool {
                return None;
            }
            Some((fn_item, cfg_gate_attrs(&fn_item.attrs)))
        })
        .collect();
    if tool_fns.is_empty() && !allow_empty {
        return Err(syn::Error::new_spanned(
            &item_impl.self_ty,
            format!(
                "`#[tool_router]` found no `#[tool]` fn in this impl block, so `Self::{router}()` \
                 would serve no tools\n\
                 note: a `macro_rules!` invocation inside the impl block is not expanded before \
                 this attribute runs, so any `#[tool]` fn it generates is invisible here; let the \
                 `macro_rules!` emit the whole `#[tool_router] impl` instead\n\
                 note: use `#[tool_router(allow_empty)]` if an empty router is intended"
            ),
        ));
    }
    // A cfg-gated method is removed, along with the `{name}_tool_attr` helper that
    // `#[tool]` would have emitted, only after this macro returns. The registration
    // has to carry the same `#[cfg]` / `#[cfg_attr]`. Those attributes cannot sit on
    // a `.with_route(...)` chain, and `#[cfg]` cannot remove an assignment expression,
    // so a gated method is registered by rebinding `let router`. Ungated routers keep
    // the chain, which is what existing expansions emit.
    let router_fn = if tool_fns.iter().any(|(_, cfgs)| !cfgs.is_empty()) {
        let mut registrations = Vec::with_capacity(tool_fns.len());
        for (fn_item, cfgs) in &tool_fns {
            let handler = &fn_item.sig.ident;
            let tool_attr_fn_ident = format_ident!("{handler}_tool_attr");
            let cfgs = cfgs.iter();
            registrations.push(quote! {
                #(#cfgs)*
                let router = router.with_route((Self::#tool_attr_fn_ident(), Self::#handler));
            });
        }
        // Rebinding `router` and then returning it trips `let_and_return` whenever
        // the last surviving registration is a `let`. The shape is required so
        // `#[cfg]` can drop a registration.
        syn::parse2::<ImplItem>(quote! {
            #[allow(clippy::let_and_return)]
            #vis fn #router() -> rmcp::handler::server::router::tool::ToolRouter<Self> {
                let router = rmcp::handler::server::router::tool::ToolRouter::<Self>::new();
                #(#registrations)*
                router
            }
        })?
    } else {
        let mut routers = Vec::with_capacity(tool_fns.len());
        for (fn_item, _) in &tool_fns {
            let handler = &fn_item.sig.ident;
            let tool_attr_fn_ident = format_ident!("{handler}_tool_attr");
            routers.push(quote! {
                .with_route((Self::#tool_attr_fn_ident(), Self::#handler))
            });
        }
        syn::parse2::<ImplItem>(quote! {
            #vis fn #router() -> rmcp::handler::server::router::tool::ToolRouter<Self> {
                rmcp::handler::server::router::tool::ToolRouter::<Self>::new()
                    #(#routers)*
            }
        })?
    };
    item_impl.items.push(router_fn);

    if !server_handler {
        return Ok(item_impl.into_token_stream());
    }

    if item_impl.trait_.is_some() {
        return Err(syn::Error::new_spanned(
            item_impl,
            "`server_handler` is only supported on inherent impl blocks (e.g. `impl MyType { ... }`)",
        ));
    }

    let self_ty = &item_impl.self_ty;
    let (impl_generics, ty_generics, where_clause) = item_impl.generics.split_for_impl();

    Ok(quote! {
        #item_impl

        #[::rmcp::tool_handler(router = Self::#router())]
        impl #impl_generics ::rmcp::ServerHandler for #self_ty #ty_generics #where_clause {}
    })
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn tool_router_attribute_parses_router_visibility_and_defaults_server_handler_off()
    -> syn::Result<()> {
        let attr = quote! {
            router = test_router,
            vis = "pub(crate)"
        };
        let attr_args = NestedMeta::parse_meta_list(attr)?;
        let ToolRouterAttribute {
            router,
            vis,
            server_handler,
            allow_empty,
        } = ToolRouterAttribute::from_list(&attr_args)?;
        assert_eq!(router.to_string(), "test_router");
        assert!(vis.is_some(), "vis = \"pub(crate)\" should parse");
        assert!(
            !server_handler,
            "server_handler should default to false when omitted"
        );
        assert!(
            !allow_empty,
            "allow_empty should default to false when omitted"
        );
        Ok(())
    }

    #[test]
    fn tool_router_attribute_parses_server_handler_flag() -> syn::Result<()> {
        let attr = quote! {
            router = custom_router,
            server_handler
        };
        let attr_args = NestedMeta::parse_meta_list(attr)?;
        let ToolRouterAttribute {
            router,
            server_handler,
            ..
        } = ToolRouterAttribute::from_list(&attr_args)?;
        assert_eq!(router.to_string(), "custom_router");
        assert!(server_handler);
        Ok(())
    }

    #[test]
    fn tool_router_rejects_an_impl_without_directly_visible_tool_fns() {
        let input = quote! {
            impl Probe {
                a_capability!(broadcast = "what a capability would own");
            }
        };
        let message = tool_router(TokenStream::new(), input)
            .expect_err("an impl with no `#[tool]` fn should not compile")
            .to_string();
        assert!(
            message.contains("`Self::tool_router()` would serve no tools"),
            "{message}"
        );
        assert!(message.contains("macro_rules!"), "{message}");
        assert!(message.contains("allow_empty"), "{message}");
    }

    #[test]
    fn tool_router_names_the_custom_router_fn_when_it_is_empty() {
        let message = tool_router(quote! { router = custom_router }, quote! { impl Probe {} })
            .expect_err("an impl with no `#[tool]` fn should not compile")
            .to_string();
        assert!(
            message.contains("`Self::custom_router()` would serve no tools"),
            "{message}"
        );
    }

    #[test]
    fn tool_router_accepts_an_impl_with_a_tool_fn() -> syn::Result<()> {
        let input = quote! {
            impl Probe {
                #[tool(description = "probe")]
                async fn probe(&self) -> String { "probed".to_owned() }
            }
        };
        let generated = tool_router(TokenStream::new(), input)?.to_string();
        assert!(generated.contains("with_route"), "{generated}");
        assert!(
            !generated.contains("let mut"),
            "ungated routers stay a method chain: {generated}"
        );
        Ok(())
    }

    #[test]
    fn tool_router_forwards_cfg_onto_the_registration() -> syn::Result<()> {
        let input = quote! {
            impl Probe {
                #[tool(description = "always")]
                async fn available(&self) -> String { String::new() }

                #[cfg(any())]
                #[tool(description = "hidden")]
                async fn optional(&self) -> String { String::new() }

                #[tool(description = "stacked")]
                #[cfg(all())]
                #[cfg_attr(all(), cfg(any()))]
                async fn stacked(&self) -> String { String::new() }
            }
        };
        let generated = tool_router(TokenStream::new(), input)?.to_string();
        let flat: String = generated.chars().filter(|ch| !ch.is_whitespace()).collect();
        assert!(
            flat.contains(
                "#[cfg(any())]letrouter=router.with_route((Self::optional_tool_attr(),Self::optional))"
            ),
            "{generated}"
        );
        assert!(
            flat.contains("#[cfg(all())]#[cfg_attr(all(),cfg(any()))]letrouter=router.with_route((Self::stacked_tool_attr(),Self::stacked))"),
            "{generated}"
        );
        assert!(
            flat.contains(
                "letrouter=router.with_route((Self::available_tool_attr(),Self::available))"
            ),
            "{generated}"
        );
        let body = &flat[flat.find("fntool_router(").expect("router fn")..];
        let available = body
            .find("available_tool_attr")
            .expect("available registration");
        assert!(
            !body[..available].contains("cfg("),
            "the ungated registration must not sit under a cfg: {generated}"
        );
        Ok(())
    }

    #[test]
    fn tool_router_allow_empty_generates_a_router_without_routes() -> syn::Result<()> {
        let generated = tool_router(quote! { allow_empty }, quote! { impl Probe {} })?.to_string();
        assert!(generated.contains("fn tool_router"), "{generated}");
        assert!(!generated.contains("with_route"), "{generated}");
        Ok(())
    }
}
