//! Policy validation and authorization for HADL workflows.
//!
//! This crate provides runtime authorization checking for HADL workflows.
//! It validates (Principal, Action, Resource) triplets against policies
//! before allowing tool execution, using the Cedar policy engine.

mod triplet;
mod provenance;
mod policy_spec;
mod validator;
mod cedar;

pub use triplet::{Principal, Action, Resource, AuthTriplet, FileAccessType};
pub use provenance::{Provenance, DataLineage};
pub use policy_spec::{
    PolicySpec, Policy, Effect, PrincipalPattern, ActionPattern,
    ResourcePattern, Condition, EnforcementConfig, EnforcementMode,
};
pub use validator::{PolicyValidator, Decision, Violation};
pub use cedar::CedarValidator;
