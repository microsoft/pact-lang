//! `ToTokens` implementations for all AST types.
//!
//! These emit Rust code that reconstructs the AST at runtime.
//! Spans are replaced with `Span::call_site()` since they are only
//! needed at compile-time for error reporting.

use proc_macro2::TokenStream;
use quote::{quote, ToTokens};

use crate::ast::*;

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

/// Emit a `Span::call_site()` token.
fn span_tokens() -> TokenStream {
    quote! { ::proc_macro2::Span::call_site() }
}

/// Emit `None` or `Some(inner)` for an optional ToTokens value.
fn option_tokens<T: ToTokens>(opt: &Option<T>) -> TokenStream {
    match opt {
        Some(val) => quote! { Some(#val) },
        None => quote! { None },
    }
}

// ---------------------------------------------------------------------------
// Ident, LitStr
// ---------------------------------------------------------------------------

impl ToTokens for Ident {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        let name = &self.name;
        let span = span_tokens();
        tokens.extend(quote! {
            ::syntax::Ident { name: #name.to_string(), span: #span }
        });
    }
}

impl ToTokens for LitStr {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        let value = &self.value;
        let span = span_tokens();
        tokens.extend(quote! {
            ::syntax::LitStr { value: #value.to_string(), span: #span }
        });
    }
}

// ---------------------------------------------------------------------------
// Prompt
// ---------------------------------------------------------------------------

impl ToTokens for Prompt {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        match self {
            Prompt::Lit(lit) => {
                tokens.extend(quote! { ::syntax::Prompt::Lit(#lit) });
            }
            Prompt::Antiquote(expr) => {
                // Evaluate the Rust expression at the call site and wrap in a Lit.
                let span = span_tokens();
                tokens.extend(quote! {
                    ::syntax::Prompt::Lit(::syntax::LitStr {
                        value: (#expr).to_string(),
                        span: #span,
                    })
                });
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Type
// ---------------------------------------------------------------------------

impl ToTokens for Type {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        match self {
            Type::Unit => tokens.extend(quote! { ::syntax::Type::Unit }),
            Type::String => tokens.extend(quote! { ::syntax::Type::String }),
            Type::Size => tokens.extend(quote! { ::syntax::Type::Size }),
            Type::Bool => tokens.extend(quote! { ::syntax::Type::Bool }),
            Type::Schema => tokens.extend(quote! { ::syntax::Type::Schema }),
            Type::Array(inner) => {
                tokens.extend(quote! { ::syntax::Type::Array(Box::new(#inner)) });
            }
            Type::Arrow(from, to) => {
                tokens.extend(quote! { ::syntax::Type::Arrow(Box::new(#from), Box::new(#to)) });
            }
            Type::Record(fields) => {
                let field_tokens: Vec<_> = fields.iter().map(|f| {
                    let name = &f.name;
                    let ty = &f.ty;
                    quote! { ::syntax::Field { name: #name, ty: #ty } }
                }).collect();
                tokens.extend(quote! { ::syntax::Type::Record(vec![#(#field_tokens),*]) });
            }
            Type::Named(ident) => {
                tokens.extend(quote! { ::syntax::Type::Named(#ident) });
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Field, FieldInit, Param
// ---------------------------------------------------------------------------

impl ToTokens for Field {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        let name = &self.name;
        let ty = &self.ty;
        tokens.extend(quote! {
            ::syntax::Field { name: #name, ty: #ty }
        });
    }
}

impl ToTokens for FieldInit {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        let name = &self.name;
        let value = &self.value;
        tokens.extend(quote! {
            ::syntax::FieldInit { name: #name, value: #value }
        });
    }
}

impl ToTokens for Param {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        let name = &self.name;
        let ty = &self.ty;
        tokens.extend(quote! {
            ::syntax::Param { name: #name, ty: #ty }
        });
    }
}

// ---------------------------------------------------------------------------
// Expr
// ---------------------------------------------------------------------------

impl ToTokens for Expr {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        match self {
            // --- Literals ---
            Expr::StringLit(lit) => {
                tokens.extend(quote! { ::syntax::Expr::StringLit(#lit) });
            }
            Expr::SizeLit { value, .. } => {
                let span = span_tokens();
                tokens.extend(quote! {
                    ::syntax::Expr::SizeLit { value: #value, span: #span }
                });
            }
            Expr::BoolLit { value, .. } => {
                let span = span_tokens();
                tokens.extend(quote! {
                    ::syntax::Expr::BoolLit { value: #value, span: #span }
                });
            }

            // --- Bindings & control flow ---
            Expr::Let { name, ty, value, mutable } => {
                let ty_tokens = match ty {
                    Some(t) => quote! { Some(#t) },
                    None => quote! { None },
                };
                tokens.extend(quote! {
                    ::syntax::Expr::Let {
                        name: #name,
                        ty: #ty_tokens,
                        value: Box::new(#value),
                        mutable: #mutable,
                    }
                });
            }
            Expr::Assign { target, value } => {
                tokens.extend(quote! {
                    ::syntax::Expr::Assign {
                        target: #target,
                        value: Box::new(#value),
                    }
                });
            }
            Expr::For { item, collection, body } => {
                tokens.extend(quote! {
                    ::syntax::Expr::For {
                        item: #item,
                        collection: Box::new(#collection),
                        body: Box::new(#body),
                    }
                });
            }
            Expr::While { cond, body } => {
                tokens.extend(quote! {
                    ::syntax::Expr::While {
                        cond: Box::new(#cond),
                        body: Box::new(#body),
                    }
                });
            }
            Expr::If { cond, then_body, else_body } => {
                let else_tokens = match else_body {
                    Some(e) => quote! { Some(Box::new(#e)) },
                    None => quote! { None },
                };
                tokens.extend(quote! {
                    ::syntax::Expr::If {
                        cond: Box::new(#cond),
                        then_body: Box::new(#then_body),
                        else_body: #else_tokens,
                    }
                });
            }

            // --- Concurrency ---
            Expr::Await(inner) => {
                tokens.extend(quote! { ::syntax::Expr::Await(Box::new(#inner)) });
            }

            // --- Prompts ---
            Expr::User(prompt) => {
                tokens.extend(quote! { ::syntax::Expr::User(#prompt) });
            }
            Expr::Tool { prompt, principal } => {
                let p = option_tokens(principal);
                tokens.extend(quote! { ::syntax::Expr::Tool { prompt: #prompt, principal: #p } });
            }
            Expr::Agent { prompt, principal } => {
                let p = option_tokens(principal);
                tokens.extend(quote! { ::syntax::Expr::Agent { prompt: #prompt, principal: #p } });
            }

            // --- Data constructors ---
            Expr::Array(elems) => {
                tokens.extend(quote! { ::syntax::Expr::Array(vec![#(#elems),*]) });
            }
            Expr::Record(fields) => {
                tokens.extend(quote! { ::syntax::Expr::Record(vec![#(#fields),*]) });
            }
            Expr::RecordUpdate { base, updates } => {
                tokens.extend(quote! {
                    ::syntax::Expr::RecordUpdate {
                        base: Box::new(#base),
                        updates: vec![#(#updates),*],
                    }
                });
            }

            // --- Operators ---
            Expr::Eq(l, r) => {
                tokens.extend(quote! { ::syntax::Expr::Eq(Box::new(#l), Box::new(#r)) });
            }
            Expr::NotEq(l, r) => {
                tokens.extend(quote! { ::syntax::Expr::NotEq(Box::new(#l), Box::new(#r)) });
            }
            Expr::Lt(l, r) => {
                tokens.extend(quote! { ::syntax::Expr::Lt(Box::new(#l), Box::new(#r)) });
            }
            Expr::Le(l, r) => {
                tokens.extend(quote! { ::syntax::Expr::Le(Box::new(#l), Box::new(#r)) });
            }
            Expr::Gt(l, r) => {
                tokens.extend(quote! { ::syntax::Expr::Gt(Box::new(#l), Box::new(#r)) });
            }
            Expr::Ge(l, r) => {
                tokens.extend(quote! { ::syntax::Expr::Ge(Box::new(#l), Box::new(#r)) });
            }
            Expr::Index { base, index } => {
                tokens.extend(quote! {
                    ::syntax::Expr::Index {
                        base: Box::new(#base),
                        index: Box::new(#index),
                    }
                });
            }
            Expr::FieldAccess { base, field } => {
                tokens.extend(quote! {
                    ::syntax::Expr::FieldAccess {
                        base: Box::new(#base),
                        field: #field,
                    }
                });
            }

            // --- Names & sequencing ---
            Expr::Var(ident) => {
                tokens.extend(quote! { ::syntax::Expr::Var(#ident) });
            }
            Expr::Seq(exprs) => {
                tokens.extend(quote! { ::syntax::Expr::Seq(vec![#(#exprs),*]) });
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Declarations
// ---------------------------------------------------------------------------

impl ToTokens for TypeDecl {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        let name = &self.name;
        let ty = &self.ty;
        tokens.extend(quote! {
            ::syntax::TypeDecl { name: #name, ty: #ty }
        });
    }
}

impl ToTokens for WorkflowDecl {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        let name = &self.name;
        let params = &self.params;
        let ret_type = &self.ret_type;
        let body = &self.body;
        tokens.extend(quote! {
            ::syntax::WorkflowDecl {
                name: #name,
                params: vec![#(#params),*],
                ret_type: #ret_type,
                body: #body,
            }
        });
    }
}

impl ToTokens for Declaration {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        match self {
            Declaration::Workflow(w) => {
                tokens.extend(quote! { ::syntax::Declaration::Workflow(#w) });
            }
            Declaration::Type(t) => {
                tokens.extend(quote! { ::syntax::Declaration::Type(#t) });
            }
        }
    }
}

impl ToTokens for Program {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        let decls = &self.declarations;
        tokens.extend(quote! {
            ::syntax::Program {
                declarations: vec![#(#decls),*],
            }
        });
    }
}
