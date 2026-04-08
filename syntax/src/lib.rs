mod ast;
mod pest_parse;
pub mod check;

pub use ast::*;  // includes PrincipalRef
pub use pest_parse::{parse_program, parse_expr};
pub use check::{TypeEnv, TypeError, check_program, check_expr, infer_expr, resolve, schema_to_type};
