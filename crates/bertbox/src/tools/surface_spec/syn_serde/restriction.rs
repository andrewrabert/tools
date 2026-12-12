// SPDX-License-Identifier: Apache-2.0 OR MIT

pub use crate::tools::surface_spec::syn_serde::{
    ast_enum::{FieldMutability, Visibility},
    ast_struct::VisRestricted,
};

impl Visibility {
    pub(crate) const fn is_inherited(&self) -> bool {
        matches!(self, Self::Inherited)
    }
}

impl FieldMutability {
    pub(crate) const fn is_none(&self) -> bool {
        matches!(self, Self::None)
    }
}
