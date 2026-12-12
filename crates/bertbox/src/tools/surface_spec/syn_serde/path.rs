// SPDX-License-Identifier: Apache-2.0 OR MIT

pub use crate::tools::surface_spec::syn_serde::{
    ast_enum::{GenericArgument, PathArguments},
    ast_struct::{
        AngleBracketedGenericArguments, AssocConst, AssocType, Constraint,
        ParenthesizedGenericArguments, Path, PathSegment, QSelf,
    },
};

impl PathArguments {
    pub(crate) const fn is_none(&self) -> bool {
        match self {
            Self::None => true,
            Self::AngleBracketed(_) | Self::Parenthesized(_) => false,
        }
    }
}
