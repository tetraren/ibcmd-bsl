//! FormatRouter v2: resolve a CF / CFE <-> XML operation into a pure, explicit codec route.
//!
//! All probing, manifest validation and conflict checks happen strictly inside
//! [`FormatResolver`]. The resulting [`FormatPlan`] is an immutable value type
//! with zero filesystem I/O and zero build-number string heuristics: downstream
//! stages match exhaustively on [`BuildCodecRoute`] or [`ExportCodecRoute`].

use std::path::Path;

use anyhow::{Context, Result, bail, ensure};
use ibcmd_cf::{
    archive::PackedCfArchive,
    payload::{PayloadDecoder, PayloadEncoding},
};
use ibcmd_core::limits::ResourceLimits;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use sha1::{Digest, Sha1};

use crate::legacy_version::InfobaseConfigSourceVersion as Xml;
use crate::metadata_model::{
    brace::{Brace, parse_row},
    root::{self, ConfigurationShape},
    xml::MetadataXml,
};
use crate::mssql_extension_stage::{
    is_readable_container_storage_format, is_writable_container_storage_format,
    validate_container_configinfo_manifest,
};
use crate::platform::{self, FormLayout, PlatformSpec};

pub const MANIFEST: &str = ".ibcmd-format.json";

const CONFIGURATION_SECTION_UUID: &str = "9cd510cd-abfc-11d4-9434-004095e12fc7";

/// Container package family resolved by [`FormatResolver`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PackageKind {
    Configuration,
    Extension,
}

/// Physical storage layout of a CF/CFE configuration root.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StorageProfile {
    /// Historical 8.3 revisions 52..=66 (read-only).
    Historical(u32),
    /// Configuration revision 67 (8.3.10..=8.3.23).
    V67,
    /// Configuration revision 68 (8.3.24..=8.3.27).
    V68,
    /// Configuration revision 76 (8.5.1+).
    V76,
}

impl StorageProfile {
    pub const fn from_revision(revision: u32) -> Option<Self> {
        match revision {
            52..=66 => Some(Self::Historical(revision)),
            67 => Some(Self::V67),
            68 => Some(Self::V68),
            76 => Some(Self::V76),
            _ => None,
        }
    }

    pub const fn configuration_revision(self) -> u32 {
        match self {
            Self::Historical(rev) => rev,
            Self::V67 => 67,
            Self::V68 => 68,
            Self::V76 => 76,
        }
    }

    pub const fn is_writable(self) -> bool {
        matches!(self, Self::V67 | Self::V68 | Self::V76)
    }

    pub const fn native_xml(self) -> Xml {
        match self {
            Self::Historical(_) | Self::V67 | Self::V68 => Xml::V2_20,
            Self::V76 => Xml::V2_21,
        }
    }

    pub const fn form_layout(self) -> FormLayout {
        match self {
            Self::Historical(_) | Self::V67 | Self::V68 => FormLayout::V8_3,
            Self::V76 => FormLayout::V8_5_1,
        }
    }

    pub fn configuration_shape(self) -> Result<ConfigurationShape> {
        match self {
            Self::V67 => Ok(ConfigurationShape::V67),
            Self::V68 => Ok(ConfigurationShape::V68),
            Self::V76 => Ok(ConfigurationShape::V76),
            Self::Historical(rev) => {
                bail!("historical revision {rev} is read-only; select an explicit target")
            }
        }
    }
}

/// Sealed, exhaustive XML -> CF/CFE compilation route.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum BuildCodecRoute {
    /// XML 2.20 -> CF/CFE V67 (8.3.10..8.3.23)
    Xml2_20ToV67,
    /// XML 2.20 -> CF/CFE V68 (8.3.24..8.3.27)
    Xml2_20ToV68,
    /// XML 2.21 -> CF/CFE V68 (manifest-preserved 8.3 storage layout from 8.5 XML)
    Xml2_21ToV68,
    /// XML 2.20 -> CF/CFE V76 (explicit upgrade import of 2.20 XML into 8.5.1 storage)
    Xml2_20ToV76,
    /// XML 2.21 -> CF/CFE V76 (native 8.5.1 storage)
    Xml2_21ToV76,
}

impl BuildCodecRoute {
    pub fn resolve(input_xml: Xml, target: StorageProfile) -> Result<Self> {
        match (input_xml, target) {
            (Xml::V2_20, StorageProfile::V67) => Ok(Self::Xml2_20ToV67),
            (Xml::V2_20, StorageProfile::V68) => Ok(Self::Xml2_20ToV68),
            (Xml::V2_21, StorageProfile::V68) => Ok(Self::Xml2_21ToV68),
            (Xml::V2_20, StorageProfile::V76) => Ok(Self::Xml2_20ToV76),
            (Xml::V2_21, StorageProfile::V76) => Ok(Self::Xml2_21ToV76),
            (Xml::V2_21, StorageProfile::V67) => {
                bail!("XML 2.21 cannot target V67 storage without an explicit downgrade")
            }
            (_, StorageProfile::Historical(rev)) => {
                bail!("historical revision {rev} is read-only; select an explicit target")
            }
        }
    }

    pub const fn input_xml(self) -> Xml {
        match self {
            Self::Xml2_20ToV67 | Self::Xml2_20ToV68 | Self::Xml2_20ToV76 => Xml::V2_20,
            Self::Xml2_21ToV68 | Self::Xml2_21ToV76 => Xml::V2_21,
        }
    }

    pub const fn storage_profile(self) -> StorageProfile {
        match self {
            Self::Xml2_20ToV67 => StorageProfile::V67,
            Self::Xml2_20ToV68 | Self::Xml2_21ToV68 => StorageProfile::V68,
            Self::Xml2_20ToV76 | Self::Xml2_21ToV76 => StorageProfile::V76,
        }
    }

    pub const fn form_layout(self) -> FormLayout {
        self.storage_profile().form_layout()
    }
}

/// Sealed, exhaustive CF/CFE -> XML export route.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ExportCodecRoute {
    /// 8.3 storage (Historical / V67 / V68) -> XML 2.20
    V83StorageToXml2_20,
    /// 8.3 storage (Historical / V67 / V68) -> XML 2.21 projection
    V83StorageToXml2_21,
    /// 8.5.1 storage (V76) -> XML 2.21
    V76StorageToXml2_21,
    /// Explicit CFE projection: V76 extension with 8.3.x compatibility -> XML 2.20
    V76ExtensionToXml2_20,
}

impl ExportCodecRoute {
    pub fn resolve(source: StorageProfile, output_xml: Xml) -> Result<Self> {
        match (source, output_xml) {
            (
                StorageProfile::Historical(_) | StorageProfile::V67 | StorageProfile::V68,
                Xml::V2_20,
            ) => Ok(Self::V83StorageToXml2_20),
            (
                StorageProfile::Historical(_) | StorageProfile::V67 | StorageProfile::V68,
                Xml::V2_21,
            ) => Ok(Self::V83StorageToXml2_21),
            (StorageProfile::V76, Xml::V2_21) => Ok(Self::V76StorageToXml2_21),
            (StorageProfile::V76, Xml::V2_20) => {
                bail!("CF revision 76 requires explicit migration to XML 2.20")
            }
        }
    }

    /// Resolves an extension export route. Unlike ordinary CF, native 8.3.27
    /// platforms export V76 extensions whose stored compatibility stays within
    /// 8.3.x (`<= 80327`) as XML 2.20 when explicitly requested.
    pub fn resolve_extension(
        source: StorageProfile,
        config_compatibility: u32,
        extension_compatibility: u32,
        output_xml: Xml,
        explicit_request: bool,
    ) -> Result<Self> {
        match (source, output_xml) {
            (StorageProfile::V76, Xml::V2_20)
                if explicit_request
                    && config_compatibility <= 80327
                    && extension_compatibility <= 80327 =>
            {
                Ok(Self::V76ExtensionToXml2_20)
            }
            _ => Self::resolve(source, output_xml),
        }
    }

    pub const fn output_xml(self) -> Xml {
        match self {
            Self::V83StorageToXml2_20 | Self::V76ExtensionToXml2_20 => Xml::V2_20,
            Self::V83StorageToXml2_21 | Self::V76StorageToXml2_21 => Xml::V2_21,
        }
    }
}

/// Explicit operation route produced by [`FormatResolver`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(tag = "direction", content = "codec", rename_all = "snake_case")]
pub enum CodecRoute {
    Build(BuildCodecRoute),
    Export(ExportCodecRoute),
}

/// Persisted `.ibcmd-format.json` manifest for ordinary configurations (schema v1).
/// Byte-compatible with existing CF v1 consumers and BSLunpack.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct CfManifestV1 {
    pub schema_version: u32,
    pub configuration_uuid: String,
    pub xml: String,
    pub compatibility: u32,
    pub configuration_revision: u32,
    pub version_code: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stored_extension_compatibility: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version_compatibility: Option<u32>,
}

/// Persisted `.ibcmd-format.json` manifest for configuration extensions (schema v2).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct CfeManifestV2 {
    pub schema_version: u32,
    pub kind: String,
    pub configuration_uuid: String,
    pub xml: String,
    pub configuration_revision: u32,
    pub storage_format: u32,
    pub configuration_compatibility: u32,
    pub extension_compatibility: u32,
    pub configinfo_code: u32,
}

/// Versioned `.ibcmd-format.json` manifest: CF v1 (unchanged) or CFE v2.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FormatManifest {
    Configuration(CfManifestV1),
    Extension(CfeManifestV2),
}

impl Serialize for FormatManifest {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        match self {
            Self::Configuration(m) => m.serialize(serializer),
            Self::Extension(m) => m.serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for FormatManifest {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        let value = serde_json::Value::deserialize(deserializer)?;
        let schema = value
            .get("schema_version")
            .and_then(serde_json::Value::as_u64)
            .ok_or_else(|| serde::de::Error::custom("missing numeric schema_version"))?;
        match schema {
            1 => serde_json::from_value::<CfManifestV1>(value)
                .map(Self::Configuration)
                .map_err(serde::de::Error::custom),
            2 => {
                let ext = serde_json::from_value::<CfeManifestV2>(value)
                    .map_err(serde::de::Error::custom)?;
                if ext.kind != "extension" {
                    return Err(serde::de::Error::custom(format!(
                        "unsupported format manifest v2 kind {:?}",
                        ext.kind
                    )));
                }
                Ok(Self::Extension(ext))
            }
            other => Err(serde::de::Error::custom(format!(
                "unsupported format manifest schema {other}"
            ))),
        }
    }
}

impl FormatManifest {
    pub const fn package_kind(&self) -> PackageKind {
        match self {
            Self::Configuration(_) => PackageKind::Configuration,
            Self::Extension(_) => PackageKind::Extension,
        }
    }

    pub const fn is_extension(&self) -> bool {
        matches!(self, Self::Extension(_))
    }

    pub fn configuration_uuid(&self) -> &str {
        match self {
            Self::Configuration(m) => &m.configuration_uuid,
            Self::Extension(m) => &m.configuration_uuid,
        }
    }

    pub fn xml(&self) -> &str {
        match self {
            Self::Configuration(m) => &m.xml,
            Self::Extension(m) => &m.xml,
        }
    }

    pub const fn configuration_revision(&self) -> u32 {
        match self {
            Self::Configuration(m) => m.configuration_revision,
            Self::Extension(m) => m.configuration_revision,
        }
    }

    pub const fn compatibility(&self) -> u32 {
        match self {
            Self::Configuration(m) => m.compatibility,
            Self::Extension(m) => m.configuration_compatibility,
        }
    }

    pub const fn extension_compatibility(&self) -> Option<u32> {
        match self {
            Self::Configuration(m) => m.stored_extension_compatibility,
            Self::Extension(m) => Some(m.extension_compatibility),
        }
    }

    pub const fn storage_format(&self) -> Option<u32> {
        match self {
            Self::Configuration(_) => None,
            Self::Extension(m) => Some(m.storage_format),
        }
    }

    pub const fn version_code(&self) -> Option<u32> {
        match self {
            Self::Configuration(m) => Some(m.version_code),
            Self::Extension(_) => None,
        }
    }

    pub const fn version_compatibility(&self) -> Option<u32> {
        match self {
            Self::Configuration(m) => m.version_compatibility,
            Self::Extension(_) => None,
        }
    }
}

/// Pure, immutable plan produced by [`FormatResolver`].
#[derive(Debug, Clone, Serialize)]
pub struct FormatPlan {
    pub selection: &'static str,
    pub platform: PlatformSpec,
    pub manifest: FormatManifest,
    pub route: CodecRoute,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub assumption: Option<&'static str>,
    #[serde(skip)]
    has_manifest: bool,
}

impl FormatPlan {
    /// Validate the actual opening tag, not a byte substring in a comment.
    pub(crate) fn check_xml_root(&self, bytes: &[u8], expected: &str) -> Result<()> {
        use quick_xml::events::Event;
        let expected_xml = self.manifest.xml();
        let mut reader = quick_xml::Reader::from_reader(bytes);
        loop {
            match reader.read_event()? {
                Event::Start(tag) | Event::Empty(tag) => {
                    ensure!(
                        tag.local_name().as_ref() == expected.as_bytes(),
                        "expected <{expected}>"
                    );
                    let mut found = false;
                    for attr in tag.attributes() {
                        let attr = attr?;
                        if attr.key.as_ref() == b"version" {
                            ensure!(
                                !found && attr.value.as_ref() == expected_xml.as_bytes(),
                                "expected <{expected}> XML {expected_xml}"
                            );
                            found = true;
                        }
                    }
                    ensure!(found, "missing <{expected}> XML version");
                    return Ok(());
                }
                Event::Eof => bail!("missing <{expected}>"),
                _ => {}
            }
        }
    }

    pub const fn package_kind(&self) -> PackageKind {
        self.manifest.package_kind()
    }

    pub const fn is_extension(&self) -> bool {
        self.manifest.is_extension()
    }

    pub const fn build_route(&self) -> Option<BuildCodecRoute> {
        match self.route {
            CodecRoute::Build(route) => Some(route),
            CodecRoute::Export(_) => None,
        }
    }

    pub const fn export_route(&self) -> Option<ExportCodecRoute> {
        match self.route {
            CodecRoute::Export(route) => Some(route),
            CodecRoute::Build(_) => None,
        }
    }

    pub const fn has_manifest(&self) -> bool {
        self.has_manifest
    }

    pub fn storage_profile(&self) -> StorageProfile {
        match StorageProfile::from_revision(self.manifest.configuration_revision()) {
            Some(profile) => profile,
            None => unreachable!("only validated plans can be constructed"),
        }
    }

    pub(crate) fn shape(&self) -> ConfigurationShape {
        match self.storage_profile() {
            StorageProfile::V67 => ConfigurationShape::V67,
            StorageProfile::V68 => ConfigurationShape::V68,
            StorageProfile::V76 => ConfigurationShape::V76,
            StorageProfile::Historical(_) => {
                unreachable!("only validated writable plans can enter a compiler")
            }
        }
    }
}

pub struct FormatResolver;

impl FormatResolver {
    pub fn dialect(value: &str) -> Result<Xml> {
        match value {
            "2.20" => Ok(Xml::V2_20),
            "2.21" => Ok(Xml::V2_21),
            _ => bail!("unknown XML dialect {value:?}; no implicit platform"),
        }
    }

    pub(crate) fn validate_manifest_storage(m: &FormatManifest) -> Result<StorageProfile> {
        match m {
            FormatManifest::Configuration(m) => Self::validate_cf_manifest_storage(m),
            FormatManifest::Extension(m) => Self::validate_cfe_manifest_storage(m),
        }
    }

    fn validate_cf_manifest_storage(m: &CfManifestV1) -> Result<StorageProfile> {
        ensure!(m.schema_version == 1, "unsupported format manifest schema");
        uuid::Uuid::parse_str(&m.configuration_uuid)?;
        let profile = StorageProfile::from_revision(m.configuration_revision).with_context(|| {
            format!(
                "unsupported CF profile: Configuration={}, compatibility={}, version={}",
                m.configuration_revision, m.compatibility, m.version_code
            )
        })?;
        if let Some(version) = m.version_compatibility {
            ensure!(
                profile == StorageProfile::V68
                    && version == 80327
                    && m.stored_extension_compatibility == Some(version)
                    && m.compatibility < version,
                "unsupported staged version compatibility"
            );
        }
        if let Some(ext) = m.stored_extension_compatibility {
            ensure!(
                (profile, m.compatibility, ext) == (StorageProfile::V76, 80327, 80501)
                    || (profile == StorageProfile::V68 && ext == 80327 && m.compatibility < ext),
                "unsupported split CF compatibility"
            );
        }
        match (profile, m.compatibility, m.version_code) {
            (
                StorageProfile::Historical(_) | StorageProfile::V67 | StorageProfile::V68,
                80300..=80327,
                216,
            ) => Ok(profile),
            (StorageProfile::V76, 80300..=80327, 216)
            | (StorageProfile::V76, 80501, 216 | 217) => Ok(profile),
            _ => bail!(
                "unsupported CF profile: Configuration={}, compatibility={}, version={}",
                m.configuration_revision,
                m.compatibility,
                m.version_code
            ),
        }
    }

    fn validate_cfe_manifest_storage(m: &CfeManifestV2) -> Result<StorageProfile> {
        ensure!(
            m.schema_version == 2 && m.kind == "extension",
            "unsupported CFE format manifest schema"
        );
        ensure!(
            m.configinfo_code == 216,
            "unsupported CFE configinfo header code {}",
            m.configinfo_code
        );
        uuid::Uuid::parse_str(&m.configuration_uuid)?;
        ensure!(
            is_readable_container_storage_format(m.storage_format),
            "unsupported CFE storage format {}",
            m.storage_format
        );
        let profile = StorageProfile::from_revision(m.configuration_revision).with_context(|| {
            format!(
                "unsupported CFE profile: Configuration={}, storage_format={}, compat={}/{}",
                m.configuration_revision,
                m.storage_format,
                m.configuration_compatibility,
                m.extension_compatibility
            )
        })?;
        let compat_allowed = |code: u32| match profile {
            StorageProfile::Historical(_) | StorageProfile::V67 | StorageProfile::V68 => {
                matches!(code, 80300..=80327)
            }
            StorageProfile::V76 => matches!(code, 80300..=80327 | 80501),
        };
        ensure!(
            compat_allowed(m.configuration_compatibility)
                && compat_allowed(m.extension_compatibility),
            "unsupported CFE profile: Configuration={}, storage_format={}, compat={}/{}",
            m.configuration_revision,
            m.storage_format,
            m.configuration_compatibility,
            m.extension_compatibility
        );
        Ok(profile)
    }

    /// XCF is a property of the project, never a guess based on a single form.
    pub fn xml_version(root: &Path) -> Result<Xml> {
        let xml = std::fs::read(root.join("Configuration.xml"))?;
        let doc = MetadataXml::parse(&xml)?;
        ensure!(
            doc.root.name == "MetaDataObject" && doc.object()?.name == "Configuration",
            "not a Configuration.xml"
        );
        Self::dialect(
            doc.root
                .attr("version")
                .context("Configuration.xml has no XML version")?,
        )
    }

    pub fn build(root: &Path, explicit: Option<PlatformSpec>) -> Result<FormatPlan> {
        let xml = std::fs::read(root.join("Configuration.xml"))?;
        let doc = MetadataXml::parse(&xml)?;
        let dialect = Self::dialect(doc.root.attr("version").context("missing XCF version")?)?;
        let object = doc.object()?;
        ensure!(
            doc.root.name == "MetaDataObject" && object.name == "Configuration",
            "not a Configuration.xml"
        );
        let props = object
            .child("Properties")
            .context("no configuration properties")?;
        if props.child("ConfigurationExtensionPurpose").is_some() {
            return Self::build_extension(root, &xml, object, props, dialect, explicit);
        }
        ensure!(
            props.children_named("CompatibilityMode").count() == 1,
            "expected one Configuration.CompatibilityMode"
        );
        let facts = root::configuration_facts(&xml)?;
        let platform = match explicit {
            Some(p) => p,
            None => platform::for_xml_version(dialect)?,
        };
        ensure!(
            platform.xml_version() == dialect,
            "XML {} cannot be compiled for {platform} without an explicit migration",
            dialect.as_str()
        );
        ensure!(
            facts.compatibility <= platform.compatibility_packed(),
            "compatibility {} exceeds platform {platform}",
            facts.compatibility
        );
        let manifest_path = root.join(MANIFEST);
        let manifest_exists = manifest_path.try_exists()?;
        let saved = if explicit.is_none() && manifest_exists {
            let meta = manifest_path.symlink_metadata()?;
            ensure!(meta.is_file() && meta.len() <= 16384, "invalid {MANIFEST}");
            let saved: FormatManifest = serde_json::from_slice(&std::fs::read(&manifest_path)?)
                .with_context(|| format!("invalid {MANIFEST}"))?;
            let FormatManifest::Configuration(saved) = saved else {
                bail!("{MANIFEST} describes an extension, not a main configuration");
            };
            ensure!(
                saved.configuration_uuid == facts.uuid
                    && saved.compatibility == facts.compatibility
                    && saved.xml == dialect.as_str(),
                "{MANIFEST} does not match Configuration.xml"
            );
            Some(saved)
        } else {
            None
        };
        let selection = if explicit.is_some() {
            "explicit"
        } else if saved.is_some() {
            "manifest"
        } else {
            "assumed"
        };
        let fresh_8327_v68 = dialect == Xml::V2_20
            && facts.compatibility == 80324
            && platform.release() == [8, 3, 27];
        let manifest = FormatManifest::Configuration(saved.unwrap_or_else(|| CfManifestV1 {
            schema_version: 1,
            configuration_uuid: facts.uuid,
            xml: dialect.as_str().into(),
            compatibility: facts.compatibility,
            configuration_revision: match dialect {
                Xml::V2_21 => 76,
                Xml::V2_20 if fresh_8327_v68 => 68,
                Xml::V2_20 if facts.shape == ConfigurationShape::V67 => 67,
                Xml::V2_20 => 68,
            },
            version_code: if facts.features.is_empty() { 216 } else { 217 },
            version_compatibility: None,
            stored_extension_compatibility: (dialect == Xml::V2_21
                && facts.compatibility == 80327
                && props.child_text("ConfigurationExtensionCompatibilityMode")
                    == Some("Version8_5_1")
                && !platform.is_exact_build())
            .then_some(80501)
            .or_else(|| {
                (fresh_8327_v68
                    && props.child_text("ConfigurationExtensionCompatibilityMode")
                        == Some("Version8_3_27"))
                .then_some(80327)
            }),
        }));
        let storage = Self::validate_manifest_storage(&manifest)?;
        ensure!(
            storage.is_writable(),
            "historical revision {} is read-only; select an explicit target",
            manifest.configuration_revision()
        );
        let route = BuildCodecRoute::resolve(dialect, storage)?;
        ensure!(
            facts.features.is_empty()
                || (storage == StorageProfile::V76 && manifest.version_code() == Some(217)),
            "selected profile cannot encode restricted features"
        );
        Ok(FormatPlan {
            selection,
            platform,
            manifest,
            route: CodecRoute::Build(route),
            assumption: (selection == "assumed").then_some("native-import-v1"),
            has_manifest: manifest_exists,
        })
    }

    fn build_extension(
        root: &Path,
        xml: &[u8],
        object: &crate::metadata_model::xml::Element,
        props: &crate::metadata_model::xml::Element,
        dialect: Xml,
        explicit: Option<PlatformSpec>,
    ) -> Result<FormatPlan> {
        ensure!(
            props.children_named("ConfigurationExtensionPurpose").count() == 1,
            "expected one Configuration.ConfigurationExtensionPurpose"
        );
        let purpose = props
            .child_text("ConfigurationExtensionPurpose")
            .unwrap_or_default()
            .trim();
        ensure!(
            matches!(purpose, "Patch" | "Customization" | "AddOn"),
            "unknown ConfigurationExtensionPurpose {purpose:?}"
        );
        ensure!(
            props
                .children_named("ConfigurationExtensionCompatibilityMode")
                .count()
                == 1,
            "expected one Configuration.ConfigurationExtensionCompatibilityMode"
        );
        let ext_compat_text = props
            .child_text("ConfigurationExtensionCompatibilityMode")
            .unwrap_or_default()
            .trim();
        let ext_compat = parse_packed_version(ext_compat_text).with_context(|| {
            format!("invalid ConfigurationExtensionCompatibilityMode {ext_compat_text:?}")
        })?;
        let compat_count = props.children_named("CompatibilityMode").count();
        ensure!(
            compat_count <= 1,
            "expected at most one Configuration.CompatibilityMode"
        );
        let explicit_cfg_compat = if compat_count == 1 {
            let text = props
                .child_text("CompatibilityMode")
                .unwrap_or_default()
                .trim();
            Some(
                parse_packed_version(text)
                    .with_context(|| format!("invalid CompatibilityMode {text:?}"))?,
            )
        } else {
            None
        };
        let uuid = object
            .attr("uuid")
            .context("Configuration.xml has no uuid")?
            .to_ascii_lowercase();
        uuid::Uuid::parse_str(&uuid)?;
        let facts = root::configuration_facts(xml)?;

        let platform = match explicit {
            Some(p) => p,
            None => platform::for_xml_version(dialect)?,
        };
        ensure!(
            platform.xml_version() == dialect,
            "XML {} cannot be compiled for {platform} without an explicit migration",
            dialect.as_str()
        );
        ensure!(
            ext_compat <= platform.compatibility_packed(),
            "extension compatibility {ext_compat} exceeds platform {platform}"
        );
        if let Some(cfg_compat) = explicit_cfg_compat {
            ensure!(
                cfg_compat <= platform.compatibility_packed(),
                "compatibility {cfg_compat} exceeds platform {platform}"
            );
        }

        let manifest_path = root.join(MANIFEST);
        let manifest_exists = manifest_path.try_exists()?;
        let saved = if explicit.is_none() && manifest_exists {
            let meta = manifest_path.symlink_metadata()?;
            ensure!(meta.is_file() && meta.len() <= 16384, "invalid {MANIFEST}");
            let saved: FormatManifest = serde_json::from_slice(&std::fs::read(&manifest_path)?)
                .with_context(|| format!("invalid {MANIFEST}"))?;
            let FormatManifest::Extension(saved) = saved else {
                bail!("{MANIFEST} describes a main configuration, not an extension");
            };
            ensure!(
                saved.configuration_uuid.eq_ignore_ascii_case(&uuid)
                    && saved.extension_compatibility == ext_compat
                    && saved.xml == dialect.as_str()
                    && explicit_cfg_compat
                        .is_none_or(|cfg| saved.configuration_compatibility == cfg),
                "{MANIFEST} does not match extension Configuration.xml"
            );
            ensure!(
                is_writable_container_storage_format(saved.storage_format),
                "legacy CFE storage format {} is read-only; select an explicit target",
                saved.storage_format
            );
            Some(saved)
        } else {
            None
        };

        let selection = if explicit.is_some() {
            "explicit"
        } else if saved.is_some() {
            "manifest"
        } else {
            "assumed"
        };

        let manifest = FormatManifest::Extension(match saved {
            Some(saved) => saved,
            None => {
                let cfg_compat = explicit_cfg_compat.unwrap_or(ext_compat);
                let configuration_revision = match dialect {
                    Xml::V2_21 => 76,
                    Xml::V2_20 => match ConfigurationShape::for_compatibility(cfg_compat) {
                        ConfigurationShape::V67 => 67,
                        ConfigurationShape::V68 => 68,
                        ConfigurationShape::V76 => 76,
                    },
                };
                ensure!(
                    is_writable_container_storage_format(cfg_compat),
                    "CFE storage format {cfg_compat} has no evidenced write gate"
                );
                CfeManifestV2 {
                    schema_version: 2,
                    kind: "extension".into(),
                    configuration_uuid: uuid,
                    xml: dialect.as_str().into(),
                    configuration_revision,
                    storage_format: cfg_compat,
                    configuration_compatibility: cfg_compat,
                    extension_compatibility: ext_compat,
                    configinfo_code: 216,
                }
            }
        });

        let storage = Self::validate_manifest_storage(&manifest)?;
        ensure!(
            storage.is_writable(),
            "historical revision {} is read-only; select an explicit target",
            manifest.configuration_revision()
        );
        let route = BuildCodecRoute::resolve(dialect, storage)?;
        ensure!(
            facts.features.is_empty() || storage == StorageProfile::V76,
            "selected profile cannot encode restricted features"
        );
        Ok(FormatPlan {
            selection,
            platform,
            manifest,
            route: CodecRoute::Build(route),
            assumption: (selection == "assumed").then_some("native-import-v1"),
            has_manifest: manifest_exists,
        })
    }

    /// Explicit upgrade import: read XML 2.20 and write native 8.5.1 (V76).
    pub(crate) fn build_native_v85_import(root: &Path, platform: PlatformSpec) -> Result<FormatPlan> {
        ensure!(
            platform.is_exact_build()
                && platform.xml_version() == Xml::V2_21
                && platform.form_layout() == FormLayout::V8_5_1,
            "unsupported native 8.5 XML import target {platform}"
        );
        let xml = std::fs::read(root.join("Configuration.xml"))?;
        let doc = MetadataXml::parse(&xml)?;
        let object = doc.object()?;
        ensure!(
            doc.root.name == "MetaDataObject"
                && object.name == "Configuration"
                && doc.root.attr("version") == Some(Xml::V2_20.as_str()),
            "native 8.5 import requires a Configuration.xml in XML 2.20"
        );
        let props = object
            .child("Properties")
            .context("no configuration properties")?;
        ensure!(
            props.children_named("CompatibilityMode").count() == 1
                && props.child("ConfigurationExtensionPurpose").is_none(),
            "native 8.5 import requires one compatibility mode in a main configuration"
        );
        let facts = root::configuration_facts(&xml)?;
        ensure!(
            facts.features.is_empty(),
            "XML 2.20 import has unsupported 8.5 features"
        );
        let manifest = FormatManifest::Configuration(CfManifestV1 {
            schema_version: 1,
            configuration_uuid: facts.uuid,
            xml: Xml::V2_20.as_str().into(),
            compatibility: facts.compatibility,
            configuration_revision: 76,
            version_code: 216,
            stored_extension_compatibility: None,
            version_compatibility: None,
        });
        let storage = Self::validate_manifest_storage(&manifest)?;
        let route = BuildCodecRoute::resolve(Xml::V2_20, storage)?;
        Ok(FormatPlan {
            selection: "native-8.5-import-2.20",
            platform,
            manifest,
            route: CodecRoute::Build(route),
            assumption: None,
            has_manifest: root.join(MANIFEST).try_exists()?,
        })
    }

    /// Probe only active catalogue members. Format16's Format15 preamble
    /// contains a different `version` and is never part of these entries.
    pub fn export(
        archive: &PackedCfArchive,
        limits: ResourceLimits,
        explicit: Option<PlatformSpec>,
    ) -> Result<Option<FormatPlan>> {
        let entries = archive.entries();
        let has = |key: &str| entries.iter().any(|e| e.name().eq_ignore_ascii_case(key));
        if has("configinfo") && !has("root") {
            let plan = Self::from_extension_records(
                explicit,
                |key| {
                    let mut found = entries
                        .iter()
                        .filter(|e| e.name().eq_ignore_ascii_case(key));
                    let entry = found
                        .next()
                        .with_context(|| format!("missing CFE record {key}"))?;
                    ensure!(found.next().is_none(), "duplicate CFE record {key}");
                    Ok(entry.payload().to_vec())
                },
                limits,
                // Full archive export immediately validates SHA-1 of every row
                // (including root) in `export_extension_entries_to_source`.
                false,
            )?;
            return Ok(Some(plan));
        }
        if crate::external::export::detect_in_archive(archive)?.is_some() {
            return Ok(None);
        }
        if !has("root") && !has("version") && !has("versions") {
            return Ok(None);
        }
        ensure!(
            has("version") && has("versions") && has("root"),
            "incomplete CF service records"
        );
        let mut decoder = PayloadDecoder::new(limits);
        Self::from_records(explicit, |key| {
            let mut found = entries
                .iter()
                .filter(|e| e.name().eq_ignore_ascii_case(key));
            let entry = found
                .next()
                .with_context(|| format!("missing CF record {key}"))?;
            ensure!(found.next().is_none(), "duplicate CF record {key}");
            let data = decoder.decode(PayloadEncoding::RawDeflate, entry.payload())?;
            parse_row(data.bytes()).with_context(|| format!("invalid CF record {key}"))
        })
    }

    /// Resolve from the index plus minimal service/root records, without loading
    /// a large configuration's or extension's modules, templates and forms.
    pub fn probe(
        path: &Path,
        limits: ResourceLimits,
        explicit: Option<PlatformSpec>,
    ) -> Result<FormatPlan> {
        let mut reader =
            ibcmd_v8::reader::StreamingReader::open(std::fs::File::open(path)?, limits)?;
        let has_configinfo = reader
            .index()
            .entries
            .iter()
            .any(|e| e.name.eq_ignore_ascii_case("configinfo"));
        let has_root = reader
            .index()
            .entries
            .iter()
            .any(|e| e.name.eq_ignore_ascii_case("root"));
        if has_configinfo && !has_root {
            return Self::from_extension_records(
                explicit,
                |key| {
                    let mut matching = reader
                        .index()
                        .entries
                        .iter()
                        .enumerate()
                        .filter(|(_, entry)| entry.name.eq_ignore_ascii_case(key));
                    let (index, _) = matching
                        .next()
                        .with_context(|| format!("missing CFE record {key}"))?;
                    ensure!(matching.next().is_none(), "duplicate CFE record {key}");
                    reader
                        .read_entry_data(index)?
                        .with_context(|| format!("missing CFE payload {key}"))
                },
                limits,
                true,
            );
        }
        let mut decoder = PayloadDecoder::new(limits);
        ensure!(
            reader
                .index()
                .entries
                .iter()
                .any(|e| e.name.eq_ignore_ascii_case("versions")),
            "no CF versions inventory"
        );
        Self::from_records(explicit, |key| {
            let mut matching = reader
                .index()
                .entries
                .iter()
                .enumerate()
                .filter(|(_, entry)| entry.name.eq_ignore_ascii_case(key));
            let (index, _) = matching
                .next()
                .with_context(|| format!("missing CF record {key}"))?;
            ensure!(matching.next().is_none(), "duplicate CF record {key}");
            let data = reader
                .read_entry_data(index)?
                .context("missing CF payload")?;
            let decoded = decoder.decode(PayloadEncoding::RawDeflate, &data)?;
            parse_row(decoded.bytes()).with_context(|| format!("invalid CF record {key}"))
        })?
        .context("not a complete CF configuration")
    }

    fn from_extension_records(
        explicit: Option<PlatformSpec>,
        mut read_packed: impl FnMut(&str) -> Result<Vec<u8>>,
        limits: ResourceLimits,
        verify_root_digest: bool,
    ) -> Result<FormatPlan> {
        let mut decoder = PayloadDecoder::new(limits);
        let packed_configinfo = read_packed("configinfo")?;
        let decoded_configinfo = decoder
            .decode(PayloadEncoding::RawDeflate, &packed_configinfo)
            .context("invalid CFE configinfo deflate payload")?;
        let configinfo = validate_container_configinfo_manifest(decoded_configinfo.bytes())
            .context("CFE configinfo manifest")?;
        let uuid = configinfo.identity.configuration_id.hyphenated().to_string();
        let packed_root = read_packed(&uuid)?;
        if verify_root_digest {
            let root_entry = configinfo
                .entries
                .iter()
                .find(|entry| entry.logical_name.eq_ignore_ascii_case(&uuid))
                .with_context(|| format!("CFE configinfo does not list root `{uuid}`"))?;
            let actual_sha1: [u8; 20] = Sha1::digest(&packed_root).into();
            ensure!(
                actual_sha1 == root_entry.packed_sha1,
                "CFE manifest digest mismatch for root `{uuid}`"
            );
        }
        let decoded_root = decoder
            .decode(PayloadEncoding::RawDeflate, &packed_root)
            .with_context(|| format!("invalid CFE root `{uuid}` deflate payload"))?;
        let row = parse_row(decoded_root.bytes())
            .with_context(|| format!("invalid CFE root `{uuid}` brace payload"))?;

        let (revision, fields) = validate_configuration_envelope(&row, &uuid)?;
        // Extension root tuple: validate md header wrapper `{0, {1|3, ...}}`,
        // purpose [44] and keep-mapping [49].
        ensure!(
            number(&row, &[3, 1, 1, 1, 0])? == 0,
            "invalid CFE root header wrapper"
        );
        let header_kind = number(&row, &[3, 1, 1, 1, 1, 0])?;
        ensure!(
            matches!(header_kind, 1 | 3),
            "unknown CFE root header kind {header_kind}"
        );
        let config_compatibility = number(&row, &[3, 1, 1, 26])?;
        let extension_compatibility = number(&row, &[3, 1, 1, 43])?;
        let purpose = number(&row, &[3, 1, 1, 44])?;
        ensure!(
            matches!(purpose, 0..=2),
            "unknown CFE extension purpose code {purpose}"
        );
        let keep_mapping = number(&row, &[3, 1, 1, 49])?;
        ensure!(
            matches!(keep_mapping, 0 | 1),
            "unknown CFE keep-mapping flag {keep_mapping}"
        );
        let _ = fields;

        let mut manifest_v2 = CfeManifestV2 {
            schema_version: 2,
            kind: "extension".into(),
            configuration_uuid: uuid,
            xml: String::new(),
            configuration_revision: revision,
            storage_format: configinfo.storage_format,
            configuration_compatibility: config_compatibility,
            extension_compatibility,
            configinfo_code: 216,
        };
        let storage = Self::validate_cfe_manifest_storage(&manifest_v2)?;
        let platform = match explicit {
            Some(p) => p,
            None => platform::for_xml_version(storage.native_xml())?,
        };
        let route = ExportCodecRoute::resolve_extension(
            storage,
            config_compatibility,
            extension_compatibility,
            platform.xml_version(),
            explicit.is_some(),
        )?;
        manifest_v2.xml = platform.xml_version().as_str().into();
        Ok(FormatPlan {
            platform,
            manifest: FormatManifest::Extension(manifest_v2),
            route: CodecRoute::Export(route),
            selection: if explicit.is_some() {
                "explicit"
            } else {
                "detected"
            },
            assumption: None,
            has_manifest: false,
        })
    }

    fn from_records(
        explicit: Option<PlatformSpec>,
        mut read: impl FnMut(&str) -> Result<Brace>,
    ) -> Result<Option<FormatPlan>> {
        let uuid = root::export::root_configuration_uuid(&read("root")?)?;
        uuid::Uuid::parse_str(&uuid)?;
        let version = read("version")?;
        let (version_code, compatibility) = parse_version(&version)?;
        let row = read(&uuid)?;
        ensure!(number(&row, &[0])? == 2, "invalid Configuration envelope");
        ensure!(
            row.at(&[1, 0])
                .and_then(Brace::as_atom)
                .is_some_and(|id| id.eq_ignore_ascii_case(&uuid)),
            "root and Configuration UUID disagree"
        );
        if explicit.is_some()
            && row.at(&[2]).and_then(Brace::as_atom) == Some("0")
            && row.at(&[3]).and_then(Brace::as_str).is_some()
        {
            return Ok(None);
        }
        let (revision, _fields) = validate_configuration_envelope(&row, &uuid)?;
        let config_compatibility = number(&row, &[3, 1, 1, 26])?;
        let extension_compatibility = number(&row, &[3, 1, 1, 43])?;
        let staged = revision == 68
            && extension_compatibility == 80327
            && config_compatibility < extension_compatibility;
        if revision >= 68 {
            ensure!(
                compatibility == config_compatibility
                    || (staged && compatibility == extension_compatibility),
                "version and Configuration compatibility disagree"
            );
        }
        let mut manifest_v1 = CfManifestV1 {
            schema_version: 1,
            configuration_uuid: uuid,
            xml: String::new(),
            configuration_revision: revision,
            compatibility: config_compatibility,
            version_compatibility: (revision == 68 && config_compatibility != compatibility)
                .then_some(compatibility),
            version_code,
            stored_extension_compatibility: (staged
                || (revision == 76 && extension_compatibility != config_compatibility))
                .then_some(extension_compatibility),
        };
        let storage = Self::validate_cf_manifest_storage(&manifest_v1)?;
        let platform = match explicit {
            Some(p) => p,
            None => platform::for_xml_version(storage.native_xml())?,
        };
        let route = ExportCodecRoute::resolve(storage, platform.xml_version())?;
        manifest_v1.xml = platform.xml_version().as_str().into();
        Ok(Some(FormatPlan {
            platform,
            manifest: FormatManifest::Configuration(manifest_v1),
            route: CodecRoute::Export(route),
            selection: if explicit.is_some() {
                "explicit"
            } else {
                "detected"
            },
            assumption: None,
            has_manifest: false,
        }))
    }
}

fn validate_configuration_envelope<'a>(row: &'a Brace, uuid: &str) -> Result<(u32, &'a [Brace])> {
    ensure!(number(row, &[0])? == 2, "invalid Configuration envelope");
    ensure!(
        row.at(&[1, 0])
            .and_then(Brace::as_atom)
            .is_some_and(|id| id.eq_ignore_ascii_case(uuid)),
        "root and Configuration UUID disagree"
    );
    ensure!(
        row.at(&[3, 0]).and_then(Brace::as_atom) == Some(CONFIGURATION_SECTION_UUID),
        "unknown Configuration section"
    );
    ensure!(
        number(row, &[3, 1, 0])? == 1,
        "invalid Configuration properties wrapper"
    );
    let revision = number(row, &[3, 1, 1, 0])?;
    let fields = row
        .at(&[3, 1, 1])
        .and_then(Brace::as_list)
        .context("no Configuration tuple")?;
    ensure!(
        matches!(
            (revision, fields.len()),
            (52..=66, 46..=59) | (67, 60) | (68, 61) | (76, 77)
        ),
        "unknown Configuration tuple revision {revision} with {} fields",
        fields.len()
    );
    Ok((revision, fields))
}

fn parse_packed_version(text: &str) -> Option<u32> {
    let rest = text.strip_prefix("Version")?;
    let mut parts = rest.split('_').map(|part| part.parse::<u32>().ok());
    let major = parts.next()??;
    let minor = parts.next()??;
    let patch = parts.next()??;
    if parts.next().is_some() || minor > 99 || patch > 99 {
        return None;
    }
    Some(major * 10000 + minor * 100 + patch)
}

fn number(row: &Brace, path: &[usize]) -> Result<u32> {
    Ok(row
        .at(path)
        .and_then(Brace::as_atom)
        .context("missing numeric format field")?
        .parse()?)
}

fn parse_version(row: &Brace) -> Result<(u32, u32)> {
    ensure!(
        row.as_list().is_some_and(|r| r.len() == 1)
            && row
                .at(&[0])
                .and_then(Brace::as_list)
                .is_some_and(|r| r.len() == 3)
            && number(row, &[0, 1])? == 0,
        "unsupported CF version envelope"
    );
    let features = row
        .at(&[0, 2])
        .and_then(Brace::as_list)
        .context("missing compatibility")?;
    let count = number(row, &[0, 2, 1])? as usize;
    ensure!(
        features.len().checked_sub(2) == Some(count),
        "invalid version feature count"
    );
    for feature in &features[2..] {
        let id = feature
            .at(&[0])
            .and_then(Brace::as_atom)
            .context("invalid feature")?;
        uuid::Uuid::parse_str(id)?;
    }
    Ok((number(row, &[0, 0])?, number(row, &[0, 2, 0])?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_routes_are_exhaustive_and_refuse_invalid_downgrades() {
        assert_eq!(
            BuildCodecRoute::resolve(Xml::V2_20, StorageProfile::V67).unwrap(),
            BuildCodecRoute::Xml2_20ToV67
        );
        assert_eq!(
            BuildCodecRoute::resolve(Xml::V2_20, StorageProfile::V68).unwrap(),
            BuildCodecRoute::Xml2_20ToV68
        );
        assert_eq!(
            BuildCodecRoute::resolve(Xml::V2_21, StorageProfile::V68).unwrap(),
            BuildCodecRoute::Xml2_21ToV68
        );
        assert_eq!(
            BuildCodecRoute::resolve(Xml::V2_20, StorageProfile::V76).unwrap(),
            BuildCodecRoute::Xml2_20ToV76
        );
        assert_eq!(
            BuildCodecRoute::resolve(Xml::V2_21, StorageProfile::V76).unwrap(),
            BuildCodecRoute::Xml2_21ToV76
        );
        assert!(BuildCodecRoute::resolve(Xml::V2_21, StorageProfile::V67).is_err());
        assert!(BuildCodecRoute::resolve(Xml::V2_20, StorageProfile::Historical(60)).is_err());
    }

    #[test]
    fn export_routes_isolate_storage_from_xml_dialect_and_refuse_v76_downgrade() {
        assert_eq!(
            ExportCodecRoute::resolve(StorageProfile::Historical(52), Xml::V2_20).unwrap(),
            ExportCodecRoute::V83StorageToXml2_20
        );
        assert_eq!(
            ExportCodecRoute::resolve(StorageProfile::V68, Xml::V2_20).unwrap(),
            ExportCodecRoute::V83StorageToXml2_20
        );
        assert_eq!(
            ExportCodecRoute::resolve(StorageProfile::V68, Xml::V2_21).unwrap(),
            ExportCodecRoute::V83StorageToXml2_21
        );
        assert_eq!(
            ExportCodecRoute::resolve(StorageProfile::V76, Xml::V2_21).unwrap(),
            ExportCodecRoute::V76StorageToXml2_21
        );
        assert!(ExportCodecRoute::resolve(StorageProfile::V76, Xml::V2_20).is_err());

        // CFE explicit 2.20 projection is permitted only when V76 compatibility stays within 8.3.x.
        assert_eq!(
            ExportCodecRoute::resolve_extension(StorageProfile::V76, 80324, 80324, Xml::V2_20, true)
                .unwrap(),
            ExportCodecRoute::V76ExtensionToXml2_20
        );
        assert!(
            ExportCodecRoute::resolve_extension(StorageProfile::V76, 80324, 80324, Xml::V2_20, false)
                .is_err()
        );
        assert!(
            ExportCodecRoute::resolve_extension(StorageProfile::V76, 80501, 80501, Xml::V2_20, true)
                .is_err()
        );
    }

    #[test]
    fn manifest_storage_validation_rejects_mismatched_profiles() {
        let valid = CfManifestV1 {
            schema_version: 1,
            configuration_uuid: "11111111-1111-4111-8111-111111111111".into(),
            xml: "2.20".into(),
            compatibility: 80327,
            configuration_revision: 68,
            version_code: 216,
            stored_extension_compatibility: None,
            version_compatibility: None,
        };
        assert_eq!(
            FormatResolver::validate_manifest_storage(&FormatManifest::Configuration(
                valid.clone()
            ))
            .unwrap(),
            StorageProfile::V68
        );

        let mut bad_ver = valid.clone();
        bad_ver.version_code = 217;
        assert!(
            FormatResolver::validate_manifest_storage(&FormatManifest::Configuration(bad_ver))
                .is_err()
        );

        let mut bad_compat = valid.clone();
        bad_compat.compatibility = 80501;
        assert!(
            FormatResolver::validate_manifest_storage(&FormatManifest::Configuration(bad_compat))
                .is_err()
        );

        let v76_80501 = CfManifestV1 {
            configuration_revision: 76,
            compatibility: 80501,
            version_code: 217,
            xml: "2.21".into(),
            ..valid
        };
        assert_eq!(
            FormatResolver::validate_manifest_storage(&FormatManifest::Configuration(v76_80501))
                .unwrap(),
            StorageProfile::V76
        );
    }

    #[test]
    fn manifest_json_preserves_cf_v1_and_roundtrips_cfe_v2() {
        let cf = FormatManifest::Configuration(CfManifestV1 {
            schema_version: 1,
            configuration_uuid: "11111111-1111-4111-8111-111111111111".into(),
            xml: "2.20".into(),
            compatibility: 80327,
            configuration_revision: 68,
            version_code: 216,
            stored_extension_compatibility: None,
            version_compatibility: None,
        });
        let cf_json = serde_json::to_string(&cf).unwrap();
        assert!(!cf_json.contains("\"kind\""));
        assert_eq!(serde_json::from_str::<FormatManifest>(&cf_json).unwrap(), cf);

        let cfe = FormatManifest::Extension(CfeManifestV2 {
            schema_version: 2,
            kind: "extension".into(),
            configuration_uuid: "22222222-2222-4222-8222-222222222222".into(),
            xml: "2.21".into(),
            configuration_revision: 76,
            storage_format: 80501,
            configuration_compatibility: 80501,
            extension_compatibility: 80501,
            configinfo_code: 216,
        });
        let cfe_json = serde_json::to_string(&cfe).unwrap();
        assert!(cfe_json.contains("\"kind\":\"extension\""));
        assert_eq!(
            serde_json::from_str::<FormatManifest>(&cfe_json).unwrap(),
            cfe
        );
        assert_eq!(
            FormatResolver::validate_manifest_storage(&cfe).unwrap(),
            StorageProfile::V76
        );

        let bad_kind = cfe_json.replace("\"extension\"", "\"configuration\"");
        assert!(serde_json::from_str::<FormatManifest>(&bad_kind).is_err());
    }

    #[test]
    fn probes_checked_in_cfe_fixtures_across_revisions() {
        let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
        let limits = ResourceLimits::default();

        // Rev 68 / 80327 -> auto 2.20
        let v68 = manifest_dir.join("tests/fixtures/external/test_extension/input.cfe");
        let plan = FormatResolver::probe(&v68, limits, None).unwrap();
        assert!(plan.is_extension());
        assert_eq!(plan.storage_profile(), StorageProfile::V68);
        assert_eq!(plan.manifest.xml(), "2.20");
        assert_eq!(plan.export_route(), Some(ExportCodecRoute::V83StorageToXml2_20));

        // Rev 76 / 80327 -> auto 2.21, explicit 8.3.27 -> V76ExtensionToXml2_20
        let v76 = manifest_dir.join("tests/fixtures/external/extension_roots/values_v85/input.cfe");
        let plan_auto = FormatResolver::probe(&v76, limits, None).unwrap();
        assert!(plan_auto.is_extension());
        assert_eq!(plan_auto.storage_profile(), StorageProfile::V76);
        assert_eq!(plan_auto.manifest.xml(), "2.21");
        assert_eq!(
            plan_auto.export_route(),
            Some(ExportCodecRoute::V76StorageToXml2_21)
        );
        let plan_explicit_220 =
            FormatResolver::probe(&v76, limits, Some(platform::parse("8.3.27").unwrap())).unwrap();
        assert_eq!(plan_explicit_220.manifest.xml(), "2.20");
        assert_eq!(
            plan_explicit_220.export_route(),
            Some(ExportCodecRoute::V76ExtensionToXml2_20)
        );

        // Historical rev 66 -> read-only V66 -> 2.20
        let v66 = manifest_dir.join("tests/fixtures/external/old_roots/ext_v66/input.cfe");
        let plan_v66 = FormatResolver::probe(&v66, limits, None).unwrap();
        assert!(plan_v66.is_extension());
        assert_eq!(plan_v66.storage_profile(), StorageProfile::Historical(66));
        assert_eq!(plan_v66.manifest.xml(), "2.20");

        // Corrupt configinfo digest fails closed in probe.
        let corrupt = manifest_dir.join("tests/fixtures/external/configinfo_mismatch/input.cfe");
        assert!(FormatResolver::probe(&corrupt, limits, None).is_err());
    }

    #[test]
    fn architecture_invariants_forbid_version_mixing_flags_and_build_identity() {
        let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
        let audited_modules = [
            "src/format_resolver.rs",
            "src/compiler/bodies/form_wire_profile.rs",
            "src/compiler/bodies/form_native.rs",
            "src/compiler/bodies/form_chart.rs",
            "src/compiler/bodies/form_planner.rs",
            "src/compiler/bodies/role_rights_writer.rs",
            "src/metadata_model/objects.rs",
            "src/metadata_model/objects_parts.rs",
            "src/metadata_model/root.rs",
            "src/metadata_model/common.rs",
            "src/mssql/empty_stage.rs",
            "src/module_blob.rs",
            "src/module_blob/form_revision_ladder.rs",
        ];
        // Split banned literals so this test itself never triggers its own check.
        let banned_tokens = [
            concat!("fresh_full_import_", "8327"),
            concat!("resolved_direct_legacy_", "8327"),
            concat!("xml_221_", "legacy"),
            concat!("write_native_8_3_", "properties"),
            concat!("ProjectionFor", "8_5"),
            concat!("XML_2_21_TREE_IN_LAYOUT_", "8_3"),
            concat!("complete_fresh_8327_", "rights"),
            concat!("write_fresh_8327_", "role_rights"),
        ];
        for rel in audited_modules {
            let text = std::fs::read_to_string(manifest_dir.join(rel))
                .unwrap_or_else(|err| panic!("failed to read {rel}: {err}"));
            for token in banned_tokens {
                assert!(
                    !text.contains(token),
                    "architecture invariant violation: banned version-mixing token `{token}` found in {rel}"
                );
            }
        }
    }
}
