use proc_macro::TokenStream;
use syn::parse_macro_input;

/// The `hadl!` macro — an embedded HADL agent language in Rust.
///
/// Parses the HADL eDSL and runs bidirectional type checking at compile time.
/// Type errors are emitted as Rust compile errors with span information.
///
/// # Syntax
///
/// ```ignore
/// hadl! {
///     type Person = { name: String, age: Size }
///
///     workflow greet(name: String) -> String {
///         tool "Generate a greeting for {name}"
///     }
/// }
/// ```
///
/// See the README for the full language reference.
#[proc_macro]
pub fn hadl(input: TokenStream) -> TokenStream {
    let program = parse_macro_input!(input as syntax::Program);

    // Type-check the program at compile time.
    if let Err(errors) = typecheck::check_program(&program) {
        let mut compile_errors = proc_macro2::TokenStream::new();
        for err in errors {
            let span = type_error_span(&err);
            let msg = err.to_string();
            compile_errors.extend(syn::Error::new(span, msg).to_compile_error());
        }
        return TokenStream::from(compile_errors);
    }

    // Emit code that constructs the AST at runtime.
    TokenStream::from(quote::quote! { #program })
}

/// Extract the span from a TypeError for compile-error reporting.
fn type_error_span(err: &typecheck::TypeError) -> proc_macro2::Span {
    use typecheck::TypeError;
    match err {
        TypeError::UndefinedVariable { span, .. }
        | TypeError::UndefinedType { span, .. }
        | TypeError::TypeMismatch { span, .. }
        | TypeError::AssignToImmutable { span, .. }
        | TypeError::FieldNotFound { span, .. }
        | TypeError::NotARecord { span, .. }
        | TypeError::NotAnArray { span, .. }
        | TypeError::NonBoolCondition { span, .. }
        | TypeError::BranchMismatch { span, .. }
        | TypeError::EmptyArrayNoContext { span, .. }
        | TypeError::HeterogeneousArray { span, .. }
        | TypeError::WorkflowReturnMismatch { span, .. }
        | TypeError::ToolRequiresAnnotation { span, .. } => *span,
    }
}
