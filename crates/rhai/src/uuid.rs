//! Universally unique identifiers.

// What the code `export_module` generates uses, by name.
#[allow(clippy::wildcard_imports)]
use rhai::plugin::*;

/// Universally unique identifiers.
#[export_module]
pub mod functions {
    use uuid::Uuid;

    /// A version 4 UUID.
    pub fn random() -> String {
        Uuid::new_v4().to_string()
    }
}

pub fn module() -> Module {
    exported_module!(functions)
}
