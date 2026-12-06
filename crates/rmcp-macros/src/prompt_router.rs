use darling::FromMeta;
use proc_macro2::TokenStream;
use quote::{format_ident, quote};
use syn::{ImplItem, ItemImpl, Visibility, parse_quote};

use crate::common::cfg_gate_attrs;

#[derive(FromMeta, Debug, Default)]
#[darling(default)]
pub struct PromptRouterAttribute {
    pub router: Option<String>,
    pub vis: Option<Visibility>,
}

pub fn prompt_router(attr: TokenStream, input: TokenStream) -> syn::Result<TokenStream> {
    let attribute = if attr.is_empty() {
        Default::default()
    } else {
        let attr_args = darling::ast::NestedMeta::parse_meta_list(attr)?;
        PromptRouterAttribute::from_list(&attr_args)?
    };

    let mut impl_block = syn::parse2::<ItemImpl>(input)?;
    let self_ty = &impl_block.self_ty;

    let router_fn_ident = attribute
        .router
        .map(|s| format_ident!("{}", s))
        .unwrap_or_else(|| format_ident!("prompt_router"));
    let vis = attribute.vis.unwrap_or(Visibility::Inherited);

    let mut prompt_fns = Vec::new();

    for item in &impl_block.items {
        let ImplItem::Fn(fn_item) = item else {
            continue;
        };
        let has_prompt_attr = fn_item.attrs.iter().any(|attr| {
            attr.path()
                .segments
                .last()
                .is_some_and(|seg| seg.ident == "prompt")
        });
        if !has_prompt_attr {
            continue;
        }
        prompt_fns.push((fn_item, cfg_gate_attrs(&fn_item.attrs)));
    }

    // Same constraint as `tool_router`: `#[cfg]` cannot decorate one call in a
    // `.with_route(...)` chain and cannot remove an assignment, while the
    // `{name}_prompt_attr` helper disappears with the method. Ungated routers
    // keep the chain.
    let router_fn: ImplItem = if prompt_fns.iter().any(|(_, cfgs)| !cfgs.is_empty()) {
        let mut registrations = Vec::with_capacity(prompt_fns.len());
        for (fn_item, cfgs) in &prompt_fns {
            let fn_ident = &fn_item.sig.ident;
            let attr_fn_ident = format_ident!("{fn_ident}_prompt_attr");
            let cfgs = cfgs.iter();
            registrations.push(quote! {
                #(#cfgs)*
                let router = router.with_route((Self::#attr_fn_ident(), Self::#fn_ident));
            });
        }
        // Same `let_and_return` allow as `tool_router`: cfg can drop a `let`, not an assignment.
        parse_quote! {
            #[allow(clippy::let_and_return)]
            #vis fn #router_fn_ident() -> rmcp::handler::server::router::prompt::PromptRouter<#self_ty> {
                let router = rmcp::handler::server::router::prompt::PromptRouter::new();
                #(#registrations)*
                router
            }
        }
    } else {
        let mut prompt_route_fn_calls = Vec::with_capacity(prompt_fns.len());
        for (fn_item, _) in &prompt_fns {
            let fn_ident = &fn_item.sig.ident;
            let attr_fn_ident = format_ident!("{fn_ident}_prompt_attr");
            prompt_route_fn_calls.push(quote! {
                .with_route((Self::#attr_fn_ident(), Self::#fn_ident))
            });
        }
        parse_quote! {
            #vis fn #router_fn_ident() -> rmcp::handler::server::router::prompt::PromptRouter<#self_ty> {
                rmcp::handler::server::router::prompt::PromptRouter::new()
                    #(#prompt_route_fn_calls)*
            }
        }
    };

    impl_block.items.push(router_fn);

    Ok(quote! {
        #impl_block
    })
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn test_prompt_router_macro() -> syn::Result<()> {
        let input = quote! {
            impl MyPromptHandler {
                #[prompt]
                async fn greeting_prompt(&self) -> Result<Vec<PromptMessage>, Error> {
                    Ok(vec![])
                }

                #[prompt]
                async fn code_review_prompt(&self, Parameters(args): Parameters<CodeReviewArgs>) -> Result<Vec<PromptMessage>, Error> {
                    Ok(vec![])
                }
            }
        };

        let result = prompt_router(TokenStream::new(), input)?;
        let result_str = result.to_string();

        // Check that the prompt_router function was generated
        assert!(result_str.contains("fn prompt_router"));
        assert!(result_str.contains("PromptRouter :: new"));
        assert!(result_str.contains("greeting_prompt_prompt_attr"));
        assert!(result_str.contains("code_review_prompt_prompt_attr"));
        assert!(
            !result_str.contains("let mut"),
            "ungated routers stay a method chain: {result_str}"
        );

        Ok(())
    }

    #[test]
    fn prompt_router_forwards_cfg_onto_the_registration() -> syn::Result<()> {
        let input = quote! {
            impl MyPromptHandler {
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
                #[cfg(all())]
                #[cfg_attr(all(), cfg(any()))]
                async fn stacked_prompt(&self) -> Vec<PromptMessage> {
                    vec![]
                }
            }
        };

        let result_str = prompt_router(TokenStream::new(), input)?.to_string();
        let flat: String = result_str
            .chars()
            .filter(|ch| !ch.is_whitespace())
            .collect();
        assert!(
            flat.contains("#[cfg(any())]letrouter=router.with_route((Self::optional_prompt_prompt_attr(),Self::optional_prompt))"),
            "{result_str}"
        );
        assert!(
            flat.contains("#[cfg(all())]#[cfg_attr(all(),cfg(any()))]letrouter=router.with_route((Self::stacked_prompt_prompt_attr(),Self::stacked_prompt))"),
            "{result_str}"
        );
        let body = &flat[flat.find("fnprompt_router(").expect("router fn")..];
        let available = body
            .find("available_prompt_prompt_attr")
            .expect("available registration");
        assert!(
            !body[..available].contains("cfg("),
            "the ungated registration must not sit under a cfg: {result_str}"
        );
        Ok(())
    }
}
