//! Explicit, sealed wire-layout profiles for managed form serialization.
//!
//! Per `docs/architecture/format-router-v2.md`:
//! - No `Default` implementation: every field is declared explicitly per profile.
//! - Adding a new storage layout forces compile-time review of every consumer.
//! - Codec logic reads profile facts/capabilities, never platform build strings.

use crate::format_resolver::StorageProfile;

/// Top-level managed-form wire family.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum FormWireKind {
    /// 8.3.x managed-form wire layout (root 50, color `{3,...}`, font `{7,...}`).
    V8_3,
    /// 8.5.1+ managed-form wire layout (root 59, color `{4,...}`, font `{8,...}`).
    V8_5_1,
}

/// Wire encoding for color tuples.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum ColorWireEncoding {
    /// `{3,...}`
    Tag3,
    /// `{4,...}`
    Tag4,
}

/// Wire encoding for font tuples.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum FontWireEncoding {
    /// `{7,...}`
    Tag7,
    /// `{8,...}`
    Tag8,
}

/// Declarative, immutable wire-layout facts for compiling a managed form body.
/// Intentionally does NOT derive `Default`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct FormWireProfile {
    pub kind: FormWireKind,
    pub form_descriptor_revision: u32,
    pub form_root_revision: u32,
    pub color_encoding: ColorWireEncoding,
    pub font_encoding: FontWireEncoding,
}

pub(crate) const FORM_WIRE_V8_3: FormWireProfile = FormWireProfile {
    kind: FormWireKind::V8_3,
    form_descriptor_revision: 13,
    form_root_revision: 50,
    color_encoding: ColorWireEncoding::Tag3,
    font_encoding: FontWireEncoding::Tag7,
};

pub(crate) const FORM_WIRE_V8_5_1: FormWireProfile = FormWireProfile {
    kind: FormWireKind::V8_5_1,
    form_descriptor_revision: 14,
    form_root_revision: 59,
    color_encoding: ColorWireEncoding::Tag4,
    font_encoding: FontWireEncoding::Tag8,
};

impl FormWireProfile {
    pub const fn for_storage(storage: StorageProfile) -> &'static Self {
        match storage {
            StorageProfile::Historical(_) | StorageProfile::V67 | StorageProfile::V68 => {
                &FORM_WIRE_V8_3
            }
            StorageProfile::V76 => &FORM_WIRE_V8_5_1,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn storage_profiles_map_to_explicit_wire_profiles() {
        let v68 = FormWireProfile::for_storage(StorageProfile::V68);
        assert_eq!(v68.kind, FormWireKind::V8_3);
        assert_eq!(v68.form_descriptor_revision, 13);
        assert_eq!(v68.form_root_revision, 50);
        assert_eq!(v68.color_encoding, ColorWireEncoding::Tag3);
        assert_eq!(v68.font_encoding, FontWireEncoding::Tag7);

        let v76 = FormWireProfile::for_storage(StorageProfile::V76);
        assert_eq!(v76.kind, FormWireKind::V8_5_1);
        assert_eq!(v76.form_descriptor_revision, 14);
        assert_eq!(v76.form_root_revision, 59);
        assert_eq!(v76.color_encoding, ColorWireEncoding::Tag4);
        assert_eq!(v76.font_encoding, FontWireEncoding::Tag8);
    }
}
