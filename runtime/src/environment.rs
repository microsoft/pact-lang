//! Unified variable environment for the HADL interpreter.
//!
//! Consolidates variable values, mutability, schema types, and provenance
//! into a single structure to prevent desynchronization bugs.

use std::collections::HashMap;

use serde_json::Value as JsonValue;
use syntax::Type;

use crate::interpolation::VarLookup;
use crate::provenance::ToolProvenance;

/// A single variable binding in the environment.
#[derive(Debug, Clone)]
pub struct Variable {
    /// The runtime JSON value.
    pub value: JsonValue,
    /// Whether the variable can be reassigned.
    pub mutable: bool,
    /// Concrete type from a resolved Schema (gradual typing).
    pub schema_type: Option<Type>,
    /// How this variable was produced (tool call provenance).
    pub provenance: Option<ToolProvenance>,
    /// Whether this variable holds a Policy value (gradual policy typing).
    pub is_policy: bool,
}

impl Variable {
    pub fn new(value: JsonValue, mutable: bool) -> Self {
        Self { value, mutable, schema_type: None, provenance: None, is_policy: false }
    }
}

/// The interpreter's variable environment.
///
/// Combines what was previously 3 separate HashMaps (env, schema_types, provenance)
/// into a single coherent structure. Type declarations remain separate since
/// they are program-level, not per-variable.
#[derive(Debug)]
pub struct Environment {
    vars: HashMap<String, Variable>,
    /// Program-level type declarations (e.g., `type Person = { ... }`).
    type_declarations: HashMap<String, Type>,
}

impl Environment {
    pub fn new() -> Self {
        Self {
            vars: HashMap::new(),
            type_declarations: HashMap::new(),
        }
    }

    /// Bind a variable with a value and mutability flag.
    pub fn bind(&mut self, name: String, value: JsonValue, mutable: bool) {
        // Preserve existing schema_type and provenance if re-binding
        let existing = self.vars.remove(&name);
        let mut var = Variable::new(value, mutable);
        if let Some(prev) = existing {
            var.schema_type = prev.schema_type;
        }
        self.vars.insert(name, var);
    }

    /// Get a variable's value and mutability.
    pub fn get(&self, name: &str) -> Option<(&JsonValue, bool)> {
        self.vars.get(name).map(|v| (&v.value, v.mutable))
    }

    /// Get a mutable reference to a variable (for in-place updates like field assignment).
    pub fn get_mut(&mut self, name: &str) -> Option<(&mut JsonValue, bool)> {
        self.vars.get_mut(name).map(|v| (&mut v.value, v.mutable))
    }

    /// Set a variable's value (for reassignment). Returns error info if immutable.
    pub fn assign(&mut self, name: &str, value: JsonValue) -> Result<(), (bool, bool)> {
        match self.vars.get_mut(name) {
            Some(var) if var.mutable => {
                var.value = value;
                Ok(())
            }
            Some(_) => Err((true, false)),  // exists but immutable
            None => Err((false, false)),     // doesn't exist
        }
    }

    /// Register a resolved schema type for a variable (gradual typing).
    pub fn set_schema_type(&mut self, name: &str, ty: Type) {
        if let Some(var) = self.vars.get_mut(name) {
            var.schema_type = Some(ty);
        }
    }

    /// Get the schema type for a variable.
    pub fn get_schema_type(&self, name: &str) -> Option<&Type> {
        self.vars.get(name).and_then(|v| v.schema_type.as_ref())
    }

    /// Check if a variable has a resolved schema type.
    pub fn has_schema_type(&self, name: &str) -> bool {
        self.vars.get(name).is_some_and(|v| v.schema_type.is_some())
    }

    /// Set provenance for a variable.
    pub fn set_provenance(&mut self, name: &str, prov: ToolProvenance) {
        if let Some(var) = self.vars.get_mut(name) {
            var.provenance = Some(prov);
        }
    }

    /// Get provenance for a variable.
    pub fn get_provenance(&self, name: &str) -> Option<&ToolProvenance> {
        self.vars.get(name).and_then(|v| v.provenance.as_ref())
    }

    /// Mark a variable as holding a Policy value.
    pub fn set_is_policy(&mut self, name: &str, val: bool) {
        if let Some(var) = self.vars.get_mut(name) {
            var.is_policy = val;
        }
    }

    /// Check if a variable holds a Policy value.
    pub fn is_policy(&self, name: &str) -> bool {
        self.vars.get(name).is_some_and(|v| v.is_policy)
    }

    /// Register a program-level type declaration.
    pub fn declare_type(&mut self, name: String, ty: Type) {
        self.type_declarations.insert(name, ty);
    }

    /// Build a `syntax::TypeEnv` from the current state for re-typechecking.
    pub fn to_type_env(&self) -> syntax::TypeEnv {
        let mut env = syntax::TypeEnv::new();

        for (name, var) in &self.vars {
            let ty = if var.schema_type.is_some() {
                // Schema-holding variables stay as Type::Schema so they can
                // be used as type annotations
                Type::Schema
            } else if var.is_policy {
                Type::Policy
            } else {
                crate::json_to_type(&var.value)
            };
            env.bind(name, ty, var.mutable);
        }

        // Register resolved schemas as type declarations
        for (name, var) in &self.vars {
            if let Some(concrete) = &var.schema_type {
                env.declare_type(name, concrete.clone());
            }
        }

        // Include program-level type declarations
        for (name, ty) in &self.type_declarations {
            env.declare_type(name, ty.clone());
        }

        env
    }

    /// Iterate over all variables (for JS context injection).
    pub fn iter(&self) -> impl Iterator<Item = (&str, &JsonValue, bool)> {
        self.vars.iter().map(|(k, v)| (k.as_str(), &v.value, v.mutable))
    }

    /// Get the causal chain of tool calls contributing to a variable.
    pub fn causal_chain(&self, var_name: &str) -> Vec<String> {
        let mut chain = Vec::new();
        let mut visited = std::collections::HashSet::new();
        self.collect_causes(var_name, &mut chain, &mut visited);
        chain
    }

    fn collect_causes(&self, var_name: &str, chain: &mut Vec<String>, visited: &mut std::collections::HashSet<String>) {
        if !visited.insert(var_name.to_string()) {
            return;
        }
        if let Some(var) = self.vars.get(var_name) {
            if let Some(prov) = &var.provenance {
                chain.push(var_name.to_string());
                for dep in &prov.depends_on {
                    self.collect_causes(dep, chain, visited);
                }
            }
        }
    }

    /// Build a `HashMap<String, (JsonValue, bool)>` view of the environment.
    ///
    /// Used for interfacing with modules that still expect the legacy HashMap
    /// format (e.g. the JS engine).
    pub fn to_var_map(&self) -> HashMap<String, (JsonValue, bool)> {
        self.vars
            .iter()
            .map(|(k, v)| (k.clone(), (v.value.clone(), v.mutable)))
            .collect()
    }
}

impl VarLookup for Environment {
    fn get_var(&self, name: &str) -> Option<(&JsonValue, bool)> {
        self.get(name)
    }
}
