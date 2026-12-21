//! Partial XML → CF / CFE compilation (`cf bootstrap --partial`).
//!
//! Compiles only the metadata objects touched by an explicit list of changed
//! files (`--files` / `--list-file`), while resolving every cross-object UUID
//! and `GeneratedType` reference against the complete `source_dir` tree. The
//! resulting minimal Format15 `.cf` / `.cfe` can be merged into a live
//! Configurator via "Сравнить, объединить с конфигурацией из файла..." without
//! closing the Configurator or writing directly to the database.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Component, Path, PathBuf};

use anyhow::{Context, Result, anyhow, bail};
use ibcmd_core::storage::{
    MultipartIdentity, StorageKey, StoragePatch, StoragePatchEntry, StoragePatchOutcome,
    StoragePatchTarget, StorageProvenance,
};
use quick_xml::Reader;
use quick_xml::events::Event;

use crate::legacy_version::InfobaseConfigSourceVersion;
use crate::metadata_model::xml::MetadataXml;

/// Root `Configuration` properties protected by `DoNotMerge` in
/// `MergeSettings.xml` whenever `Configuration.xml` itself is not in `--files`
/// (minus any root `Ext/*` property that was explicitly listed).
const ROOT_PROTECTED_PROPERTIES: &[&str] = &[
    "DefaultRoles",
    "ManagedApplicationModule",
    "SessionModule",
    "ExternalConnectionModule",
    "OrdinaryApplicationModule",
    "Help",
    "DefaultInterface",
    "DefaultStyle",
    "DefaultLanguage",
    "DefaultReportForm",
    "DefaultReportVariantForm",
    "DefaultReportSettingsForm",
    "DefaultReportAppearanceTemplate",
    "DefaultDynamicListSettingsForm",
    "DefaultSearchForm",
    "DefaultConstantsForm",
    "DefaultDataHistoryChangeHistoryForm",
    "DefaultDataHistoryVersionDataForm",
    "DefaultDataHistoryVersionDifferencesForm",
    "DefaultCollaborationSystemUsersChoiceForm",
    "CommonSettingsStorage",
    "ReportsUserSettingsStorage",
    "ReportsVariantsStorage",
    "FormDataSettingsStorage",
    "DynamicListsUserSettingsStorage",
    "URLExternalDataStorage",
    "StandaloneConfigurationRestrictionRoles",
    "CommandInterface",
    "HomePageWorkArea",
    "MainSectionCommandInterface",
    "MainSectionPicture",
    "ClientApplicationInterface",
    "ObjectAutonumerationMode",
    "Logo",
    "Splash",
];

/// External child-descriptor reference tags inside an object's `<ChildObjects>`
/// paired with their on-disk subfolder name.
const EXTERNAL_CHILD_DESCRIPTOR_TAGS: &[(&str, &str)] = &[
    ("Form", "forms"),
    ("Template", "templates"),
    ("Recalculation", "recalculations"),
    ("Subsystem", "subsystems"),
    ("Table", "tables"),
    ("Cube", "cubes"),
    ("DimensionTable", "dimensiontables"),
];

/// Resolved partial selection against a complete XML source directory.
#[derive(Debug, Clone)]
pub struct PartialSelection {
    /// Normalized relative paths of the user-selected files (excluding ignored
    /// export manifests such as `ConfigDumpInfo.xml`).
    pub selected_files: Vec<String>,
    /// Canonical relative paths of top-level descriptors explicitly touched by
    /// the user's file list (e.g. `Documents/Поступление.xml`).
    pub explicit_top_level: BTreeSet<String>,
    /// Canonical relative paths of all top-level descriptors to compile
    /// (explicitly touched plus implicit `DefaultLanguage` when needed).
    pub compiled_top_level: BTreeSet<String>,
    /// Absolute paths of the exact descriptor XMLs to compile (top-level plus
    /// only the actually touched owned Forms, Templates, nested Subsystems,
    /// Recalculations, etc. — never unrelated sibling forms/templates).
    pub selected_descriptors: Vec<PathBuf>,
    /// `<Properties><Name>` of `Configuration.xml`.
    pub configuration_name: String,
    /// `<Properties><Version>` of `Configuration.xml` (if non-empty).
    pub configuration_version: Option<String>,
    /// `<Properties><Vendor>` of `Configuration.xml` (if non-empty).
    pub configuration_vendor: Option<String>,
    /// `Language.<Name>` full name if `DefaultLanguage` was added only as a
    /// required technical dependency and not explicitly listed by the user.
    pub implicit_default_language: Option<String>,
    /// Whether `Configuration.xml` itself was explicitly listed in `--files`.
    pub explicit_root_xml: bool,
    /// Root body property names (e.g. `ManagedApplicationModule`) explicitly
    /// touched via `Ext/*` in `--files`.
    pub explicit_root_ext_properties: BTreeSet<String>,
    /// Whether `Ext/ParentConfigurations*` was explicitly selected.
    pub include_parent_configurations: bool,
    /// Canonical relative paths of form descriptors for which ONLY
    /// `.../Ext/Form/Module.bsl` was in `--files` (not `Form.xml` or the form
    /// descriptor itself).
    pub form_module_only_descriptors: BTreeSet<String>,
    /// Full 1C metadata names (e.g. `Catalog.X.Form.ФормаЭлемента`) of the
    /// module-only forms, populated for `MergeSettings.xml`.
    pub form_module_only_full_names: Vec<String>,
}

/// Reads a newline-delimited list of relative paths (UTF-8 with or without
/// BOM), trimming whitespace and ignoring blank lines.
pub fn load_list_file(path: &Path) -> Result<Vec<String>> {
    let bytes =
        fs::read(path).with_context(|| format!("failed to read list file {}", path.display()))?;
    let text = std::str::from_utf8(&bytes)
        .with_context(|| format!("list file {} is not valid UTF-8", path.display()))?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    Ok(text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(ToOwned::to_owned)
        .collect())
}

/// Resolves user-supplied file paths against the walked descriptor XMLs of
/// `root`.
pub(crate) fn resolve_partial_selection(
    root: &Path,
    descriptor_paths: &[PathBuf],
    raw_files: &[String],
) -> Result<PartialSelection> {
    if raw_files.is_empty() {
        bail!("--partial requires at least one file via --files or --list-file");
    }
    let canonical_root = fs::canonicalize(root)
        .with_context(|| format!("source directory not found: {}", root.display()))?;
    if !canonical_root.is_dir() {
        bail!("source directory is not a directory: {}", root.display());
    }

    // Index every walked descriptor XML by lowercased relative path.
    let mut descriptors_by_lower = BTreeMap::<String, (String, PathBuf)>::new();
    for path in descriptor_paths {
        if let Ok(rel) = path.strip_prefix(root) {
            let rel_str = rel.to_string_lossy().replace('\\', "/");
            descriptors_by_lower.insert(rel_str.to_lowercase(), (rel_str, path.clone()));
        }
    }

    let config_path = root.join("Configuration.xml");
    let config_bytes = fs::read(&config_path)
        .with_context(|| format!("failed to read {}", config_path.display()))?;
    let config_doc = MetadataXml::parse(&config_bytes)?;
    let config_obj = config_doc.object()?;
    let configuration_name = config_obj
        .path(&["Properties", "Name"])
        .map(|el| el.text.trim().to_owned())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| "Конфигурация".to_owned());
    let configuration_version = config_obj
        .path(&["Properties", "Version"])
        .map(|el| el.text.trim().to_owned())
        .filter(|value| !value.is_empty());
    let configuration_vendor = config_obj
        .path(&["Properties", "Vendor"])
        .map(|el| el.text.trim().to_owned())
        .filter(|value| !value.is_empty());
    let default_language_ref = config_obj
        .path(&["Properties", "DefaultLanguage"])
        .map(|el| el.text.trim().to_owned())
        .filter(|value| !value.is_empty());

    let mut selected_files = Vec::new();
    let mut explicit_top_level = BTreeSet::<String>::new();
    let mut selected_descriptor_keys = BTreeSet::<String>::new();
    let mut explicit_root_xml = false;
    let mut explicit_root_ext_properties = BTreeSet::<String>::new();
    let mut include_parent_configurations = false;
    let mut forms_with_module_edit = BTreeSet::<String>::new();
    let mut forms_with_non_module_edit = BTreeSet::<String>::new();

    for raw in raw_files {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Some(relative) = normalize_relative_path(root, &canonical_root, trimmed) else {
            bail!(
                "partial file `{trimmed}` lies outside source directory {}",
                root.display()
            );
        };
        if relative.eq_ignore_ascii_case("ConfigDumpInfo.xml") {
            continue;
        }
        let disk_path = root.join(&relative);
        if !disk_path.is_file() {
            bail!(
                "partial file `{relative}` does not exist in {}",
                root.display()
            );
        }
        let canonical_file = fs::canonicalize(&disk_path)
            .with_context(|| format!("failed to resolve partial file {}", disk_path.display()))?;
        if !canonical_file.starts_with(&canonical_root) {
            bail!(
                "partial file `{trimmed}` escapes source directory {}",
                root.display()
            );
        }

        let lower = relative.to_lowercase();
        if lower == "configuration.xml" {
            explicit_root_xml = true;
            selected_files.push(relative);
            continue;
        }
        if lower.starts_with("ext/") {
            if lower.starts_with("ext/parentconfigurations") {
                include_parent_configurations = true;
            }
            if let Some(prop_name) = root_ext_property_name(&lower) {
                explicit_root_ext_properties.insert(prop_name.to_owned());
            }
            selected_files.push(relative);
            continue;
        }

        let top_rel = top_level_descriptor_for(&relative).ok_or_else(|| {
            anyhow!(
                "partial file `{relative}` does not belong to a recognized metadata object under {}",
                root.display()
            )
        })?;
        let top_lower = top_rel.to_lowercase();
        let Some((canonical_top_rel, _)) = descriptors_by_lower.get(&top_lower) else {
            bail!(
                "partial file `{relative}` refers to top-level object `{top_rel}`, which was not found in {}",
                root.display()
            );
        };
        explicit_top_level.insert(canonical_top_rel.clone());
        selected_descriptor_keys.insert(top_lower);

        // Walk ancestor descriptor chain (e.g. `Forms/ФормаЭлемента.xml`,
        // `Templates/Макет.xml`, nested `Subsystems/Подсистема.xml`) so ONLY
        // the touched child descriptors are compiled, never untouched siblings.
        let chain = ancestor_descriptors_for(&relative, &descriptors_by_lower);
        for key in &chain {
            selected_descriptor_keys.insert(key.clone());
        }

        // Track form module-only edits for fine-grained `MergeSettings.xml`.
        if let Some((form_desc_rel, is_module_bsl)) =
            classify_form_file(&relative, &descriptors_by_lower)
        {
            if is_module_bsl {
                forms_with_module_edit.insert(form_desc_rel);
            } else {
                forms_with_non_module_edit.insert(form_desc_rel);
            }
        }

        selected_files.push(relative);
    }

    if selected_files.is_empty() {
        bail!("--partial selected no configuration files (ConfigDumpInfo.xml alone is ignored)");
    }

    let mut compiled_top_level = explicit_top_level.clone();
    let mut implicit_default_language = None;
    if let Some(lang_ref) = default_language_ref.as_deref() {
        if let Some(lang_name) = lang_ref.strip_prefix("Language.") {
            let lang_key = format!("languages/{}.xml", lang_name.to_lowercase());
            if let Some((canonical_lang_rel, _)) = descriptors_by_lower.get(&lang_key) {
                selected_descriptor_keys.insert(lang_key);
                if !explicit_top_level.contains(canonical_lang_rel) {
                    compiled_top_level.insert(canonical_lang_rel.clone());
                    implicit_default_language = Some(format!("Language.{lang_name}"));
                }
            }
        }
    }

    let mut selected_descriptors = Vec::with_capacity(selected_descriptor_keys.len());
    for key in &selected_descriptor_keys {
        if key == "configuration.xml" {
            continue;
        }
        if let Some((_, abs_path)) = descriptors_by_lower.get(key) {
            selected_descriptors.push(abs_path.clone());
        }
    }
    selected_descriptors.sort();

    let form_module_only_descriptors: BTreeSet<String> = forms_with_module_edit
        .difference(&forms_with_non_module_edit)
        .cloned()
        .collect();

    Ok(PartialSelection {
        selected_files,
        explicit_top_level,
        compiled_top_level,
        selected_descriptors,
        configuration_name,
        configuration_version,
        configuration_vendor,
        implicit_default_language,
        explicit_root_xml,
        explicit_root_ext_properties,
        include_parent_configurations,
        form_module_only_descriptors,
        form_module_only_full_names: Vec::new(),
    })
}

/// Builds an in-memory `Configuration.xml` whose `<ChildObjects>` lists only
/// `allowed_children` (`(Kind, Name)` pairs), preserving all `<InternalInfo>`,
/// `<Properties>`, namespaces, and original `<ChildObjects>` order.
pub(crate) fn build_slim_configuration_xml(
    orig_xml: &[u8],
    allowed_children: &BTreeSet<(String, String)>,
) -> Result<Vec<u8>> {
    let doc = MetadataXml::parse(orig_xml)?;
    let obj = doc.object()?;

    let mut ordered_children = Vec::<(String, String)>::new();
    let mut seen = BTreeSet::<(String, String)>::new();
    if let Some(child_objects) = obj.child("ChildObjects") {
        for child in &child_objects.children {
            let key = (child.name.clone(), child.text.trim().to_owned());
            if allowed_children.contains(&key) && seen.insert(key.clone()) {
                ordered_children.push(key);
            }
        }
    }
    for key in allowed_children {
        if seen.insert(key.clone()) {
            ordered_children.push(key.clone());
        }
    }

    let has_bom = orig_xml.starts_with(b"\xef\xbb\xbf");
    let text_bytes = if has_bom { &orig_xml[3..] } else { orig_xml };
    let text = std::str::from_utf8(text_bytes).context("Configuration.xml is not valid UTF-8")?;
    let line_ending = if text.contains("\r\n") { "\r\n" } else { "\n" };

    let replacement = if ordered_children.is_empty() {
        "<ChildObjects/>".to_owned()
    } else {
        let mut block = String::from("<ChildObjects>");
        block.push_str(line_ending);
        for (kind, name) in &ordered_children {
            block.push_str("\t\t\t<");
            block.push_str(kind);
            block.push('>');
            block.push_str(&escape_xml_text(name));
            block.push_str("</");
            block.push_str(kind);
            block.push('>');
            block.push_str(line_ending);
        }
        block.push_str("\t\t</ChildObjects>");
        block
    };

    let rewritten = replace_child_objects_section(text, &replacement)?;
    let mut out = Vec::with_capacity(rewritten.len() + 3);
    if has_bom {
        out.extend_from_slice(b"\xef\xbb\xbf");
    }
    out.extend_from_slice(rewritten.as_bytes());
    Ok(out)
}

/// Filters external child-descriptor reference tags (`<Form>`, `<Template>`,
/// `<Recalculation>`, `<Subsystem>`, `<Table>`, `<Cube>`, `<DimensionTable>`)
/// inside an object's `<ChildObjects>` so only children present in
/// `selected_descriptors_lower` remain. All inline children (`<Attribute>`,
/// `<TabularSection>`, `<Command>`, `<Dimension>`, `<Resource>`, etc.) are kept
/// verbatim.
pub(crate) fn slim_object_child_descriptors(
    orig_xml: &[u8],
    object_rel: &str,
    selected_descriptors_lower: &BTreeSet<String>,
) -> Result<Option<Vec<u8>>> {
    let has_bom = orig_xml.starts_with(b"\xef\xbb\xbf");
    let text_bytes = if has_bom { &orig_xml[3..] } else { orig_xml };
    let text = std::str::from_utf8(text_bytes)
        .with_context(|| format!("{object_rel} is not valid UTF-8"))?;

    let Some(co_open) = text.find("<ChildObjects>") else {
        return Ok(None);
    };
    let inner_start = co_open + "<ChildObjects>".len();
    let Some(co_close_rel) = text[inner_start..].rfind("</ChildObjects>") else {
        return Ok(None);
    };
    let inner_end = inner_start + co_close_rel;
    let inner = &text[inner_start..inner_end];

    let stem_lower = object_rel
        .replace('\\', "/")
        .to_lowercase()
        .trim_end_matches(".xml")
        .to_owned();

    // Scan depth-1 elements inside `<ChildObjects>` and collect byte spans of
    // unselected external child-descriptor tags.
    let mut reader = Reader::from_str(inner);
    let mut depth: usize = 0;
    let mut drop_spans = Vec::<(usize, usize)>::new();
    let mut pending_tag: Option<(&'static str, usize, String)> = None;

    loop {
        let pos_before = reader.buffer_position() as usize;
        match reader.read_event() {
            Ok(Event::Start(ref e)) => {
                depth += 1;
                if depth == 1 {
                    let local_name = e.local_name();
                    let local_owned = String::from_utf8_lossy(local_name.as_ref()).into_owned();
                    let local = local_owned.as_str();
                    if let Some((_, folder)) = EXTERNAL_CHILD_DESCRIPTOR_TAGS
                        .iter()
                        .find(|(tag, _)| *tag == local)
                    {
                        pending_tag = Some((*folder, pos_before, String::new()));
                    }
                }
            }
            Ok(Event::Text(ref e)) => {
                if depth == 1 {
                    if let Some((_, _, ref mut buf)) = pending_tag {
                        if let Ok(unescaped) = e.xml_content() {
                            buf.push_str(&unescaped);
                        }
                    }
                }
            }
            Ok(Event::End(_)) => {
                let pos_after = reader.buffer_position() as usize;
                if depth == 1 {
                    if let Some((folder, start, name)) = pending_tag.take() {
                        let expected_rel =
                            format!("{stem_lower}/{folder}/{}.xml", name.trim().to_lowercase());
                        if !selected_descriptors_lower.contains(&expected_rel) {
                            drop_spans.push((start, pos_after));
                        }
                    }
                }
                depth = depth.saturating_sub(1);
            }
            Ok(Event::Eof) => break,
            Ok(_) => {}
            Err(error) => {
                return Err(anyhow!(
                    "failed to parse <ChildObjects> in {object_rel}: {error}"
                ));
            }
        }
    }

    if drop_spans.is_empty() {
        return Ok(None);
    }

    // Expand each span to consume leading horizontal indentation and one
    // trailing line break so no blank lines are left behind.
    let inner_bytes = inner.as_bytes();
    let mut cleaned_spans = Vec::with_capacity(drop_spans.len());
    for (mut start, mut end) in drop_spans {
        while start > 0 && matches!(inner_bytes[start - 1], b' ' | b'\t') {
            start -= 1;
        }
        if end + 1 < inner_bytes.len() && inner_bytes[end] == b'\r' && inner_bytes[end + 1] == b'\n'
        {
            end += 2;
        } else if end < inner_bytes.len() && inner_bytes[end] == b'\n' {
            end += 1;
        }
        cleaned_spans.push((start, end));
    }

    let mut new_inner = String::with_capacity(inner.len());
    let mut cursor = 0usize;
    for (start, end) in cleaned_spans {
        let clamped_start = start.max(cursor);
        new_inner.push_str(&inner[cursor..clamped_start]);
        cursor = end.max(clamped_start);
    }
    new_inner.push_str(&inner[cursor..]);

    let mut out = Vec::with_capacity(orig_xml.len());
    if has_bom {
        out.extend_from_slice(b"\xef\xbb\xbf");
    }
    out.extend_from_slice(text[..inner_start].as_bytes());
    out.extend_from_slice(new_inner.as_bytes());
    out.extend_from_slice(text[inner_end..].as_bytes());
    Ok(Some(out))
}

/// Renders a native 1C `MergeSettings.xml` matching the 8.3.11–8.5.x schema.
///
/// - Sets `AllowMainConfigurationObjectDeletion=false` so objects absent from
///   the partial `.cf`/`.cfe` are never marked for deletion.
/// - Protects untouched root `Configuration` properties via `DoNotMerge` when
///   `Configuration.xml` itself was not in `--files`.
/// - Marks an implicitly included `DefaultLanguage` as `DoNotMerge`.
/// - For forms where ONLY `Ext/Form/Module.bsl` was in `--files`, keeps form
///   layout untouched (`Form: DoNotMerge`) and merges only `FormModule`
///   (`GetFromSecondConfiguration`).
pub fn render_merge_settings_xml(selection: &PartialSelection) -> String {
    let config_name = escape_xml_text(&selection.configuration_name);
    let version_line = selection
        .configuration_version
        .as_deref()
        .map(|v| format!("\t\t<Version>{}</Version>\r\n", escape_xml_text(v)))
        .unwrap_or_default();
    let vendor_line = selection
        .configuration_vendor
        .as_deref()
        .map(|v| format!("\t\t<Vendor>{}</Vendor>\r\n", escape_xml_text(v)))
        .unwrap_or_default();

    let mut xml = String::new();
    xml.push('\u{feff}');
    xml.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\r\n");
    xml.push_str(
        "<Settings xmlns=\"http://v8.1c.ru/8.3/config/merge/settings\" \
         xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
         xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" \
         version=\"1.2\" platformVersion=\"8.3.11\">\r\n",
    );
    xml.push_str("\t<MainConfiguration>\r\n");
    xml.push_str("\t\t<Name>");
    xml.push_str(&config_name);
    xml.push_str("</Name>\r\n");
    xml.push_str(&version_line);
    xml.push_str(&vendor_line);
    xml.push_str("\t</MainConfiguration>\r\n");
    xml.push_str("\t<SecondConfiguration>\r\n");
    xml.push_str("\t\t<Name>");
    xml.push_str(&config_name);
    xml.push_str("</Name>\r\n");
    xml.push_str(&version_line);
    xml.push_str(&vendor_line);
    xml.push_str("\t</SecondConfiguration>\r\n");
    xml.push_str("\t<Parameters>\r\n");
    xml.push_str("\t\t<ConfigurationsRelation>ConfigurationsNotRelated</ConfigurationsRelation>\r\n");
    xml.push_str(
        "\t\t<AllowMainConfigurationObjectDeletion>false</AllowMainConfigurationObjectDeletion>\r\n",
    );
    xml.push_str("\t\t<CopyObjectsMode>false</CopyObjectsMode>\r\n");
    xml.push_str("\t</Parameters>\r\n");

    let root_props_to_protect: Vec<&str> = if selection.explicit_root_xml {
        Vec::new()
    } else {
        ROOT_PROTECTED_PROPERTIES
            .iter()
            .copied()
            .filter(|prop| !selection.explicit_root_ext_properties.contains(*prop))
            .collect()
    };

    let has_objects = !root_props_to_protect.is_empty()
        || selection.implicit_default_language.is_some()
        || !selection.form_module_only_full_names.is_empty();

    if !has_objects {
        xml.push_str("\t<Objects/>\r\n");
    } else {
        xml.push_str("\t<Objects>\r\n");
        if !root_props_to_protect.is_empty() {
            xml.push_str("\t\t<Configuration>\r\n");
            xml.push_str("\t\t\t<Properties>\r\n");
            for prop in root_props_to_protect {
                xml.push_str("\t\t\t\t<Property name=\"");
                xml.push_str(prop);
                xml.push_str("\">\r\n");
                xml.push_str("\t\t\t\t\t<MergeRule>DoNotMerge</MergeRule>\r\n");
                xml.push_str("\t\t\t\t</Property>\r\n");
            }
            xml.push_str("\t\t\t</Properties>\r\n");
            xml.push_str("\t\t</Configuration>\r\n");
        }
        if let Some(lang_full_name) = selection.implicit_default_language.as_deref() {
            xml.push_str("\t\t<Object fullNameInSecondConfiguration=\"");
            xml.push_str(&escape_xml_attr(lang_full_name));
            xml.push_str("\">\r\n");
            xml.push_str("\t\t\t<MergeRule>DoNotMerge</MergeRule>\r\n");
            xml.push_str("\t\t</Object>\r\n");
        }
        for form_full_name in &selection.form_module_only_full_names {
            xml.push_str("\t\t<Object fullName=\"");
            xml.push_str(&escape_xml_attr(form_full_name));
            xml.push_str("\">\r\n");
            xml.push_str("\t\t\t<Properties>\r\n");
            xml.push_str("\t\t\t\t<Property name=\"Form\">\r\n");
            xml.push_str("\t\t\t\t\t<MergeRule>DoNotMerge</MergeRule>\r\n");
            xml.push_str("\t\t\t\t\t<FormModule>\r\n");
            xml.push_str("\t\t\t\t\t\t<MergeRule>GetFromSecondConfiguration</MergeRule>\r\n");
            xml.push_str("\t\t\t\t\t</FormModule>\r\n");
            xml.push_str("\t\t\t\t</Property>\r\n");
            xml.push_str("\t\t\t</Properties>\r\n");
            xml.push_str("\t\t</Object>\r\n");
        }
        xml.push_str("\t</Objects>\r\n");
    }
    xml.push_str("</Settings>");
    xml
}

/// Writes `MergeSettings.xml` to `path` (creating parent directories if needed).
pub fn write_merge_settings(path: &Path, selection: &PartialSelection) -> Result<()> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent)
            .with_context(|| format!("failed to create directory {}", parent.display()))?;
    }
    let content = render_merge_settings_xml(selection);
    fs::write(path, content.as_bytes())
        .with_context(|| format!("failed to write merge settings {}", path.display()))
}

/// Compiles a partial `.cf` `StoragePatch` for the files in `raw_files`.
pub fn partial_base_free_patch(
    root: &Path,
    source_version: InfobaseConfigSourceVersion,
    raw_files: &[String],
) -> Result<(StoragePatch, usize, PartialSelection)> {
    partial_base_free_patch_for(root, source_version, raw_files, None)
}

pub(crate) fn partial_base_free_patch_for(
    root: &Path,
    source_version: InfobaseConfigSourceVersion,
    raw_files: &[String],
    plan: Option<&crate::format_resolver::FormatPlan>,
) -> Result<(StoragePatch, usize, PartialSelection)> {
    let (stage, selection) = super::empty_stage::prepare_empty_stage_partial_for(
        root,
        Some(source_version.as_str()),
        raw_files,
        plan,
    )?;
    let failures = stage.failures().collect::<Vec<_>>();
    if !failures.is_empty() {
        let shown = failures
            .iter()
            .map(|failure| {
                format!(
                    "{} {} {}: {}",
                    failure.source,
                    failure.family,
                    failure.file_name.as_deref().unwrap_or(""),
                    failure.error
                )
            })
            .collect::<Vec<_>>()
            .join("\n");
        bail!(
            "{} rows of the partial selection cannot be compiled without a base:\n{shown}",
            failures.len()
        );
    }

    let mut entries = BTreeMap::<String, Vec<u8>>::new();
    for row in stage.rows() {
        match entries.get(&row.file_name) {
            Some(existing) if existing != &row.blob => {
                bail!(
                    "row {} is compiled twice with different bytes",
                    row.file_name
                )
            }
            Some(_) => {}
            None => {
                entries.insert(row.file_name.clone(), row.blob.clone());
            }
        }
    }

    let total: usize = entries.values().map(Vec::len).sum();
    let mut patch = Vec::with_capacity(entries.len());
    for (name, bytes) in entries {
        patch.push(StoragePatchEntry::new(
            StoragePatchTarget::new(
                StorageKey::new(&name)?,
                MultipartIdentity::single(),
                StorageProvenance::new(&format!("bootstrap:partial:{name}"))?,
            ),
            StoragePatchOutcome::compiled(bytes)?,
        ));
    }
    let budget = total.saturating_mul(2).max(1024 * 1024);
    Ok((
        StoragePatch::with_retained_byte_limit(patch, budget)?,
        total,
        selection,
    ))
}

fn root_ext_property_name(lower_rel: &str) -> Option<&'static str> {
    if lower_rel == "ext/managedapplicationmodule.bsl" {
        Some("ManagedApplicationModule")
    } else if lower_rel == "ext/sessionmodule.bsl" {
        Some("SessionModule")
    } else if lower_rel == "ext/externalconnectionmodule.bsl" {
        Some("ExternalConnectionModule")
    } else if lower_rel == "ext/ordinaryapplicationmodule.bsl" {
        Some("OrdinaryApplicationModule")
    } else if lower_rel.starts_with("ext/help") {
        Some("Help")
    } else if lower_rel == "ext/commandinterface.xml" {
        Some("CommandInterface")
    } else if lower_rel == "ext/homepageworkarea.xml" {
        Some("HomePageWorkArea")
    } else if lower_rel == "ext/mainsectioncommandinterface.xml" {
        Some("MainSectionCommandInterface")
    } else if lower_rel.starts_with("ext/mainsectionpicture") {
        Some("MainSectionPicture")
    } else if lower_rel == "ext/clientapplicationinterface.xml" {
        Some("ClientApplicationInterface")
    } else if lower_rel.starts_with("ext/logo") {
        Some("Logo")
    } else if lower_rel.starts_with("ext/splash") {
        Some("Splash")
    } else {
        None
    }
}

fn ancestor_descriptors_for(
    relative: &str,
    descriptors_by_lower: &BTreeMap<String, (String, PathBuf)>,
) -> Vec<String> {
    let mut result = Vec::new();
    let lower = relative.to_lowercase();
    if descriptors_by_lower.contains_key(&lower) {
        result.push(lower.clone());
    }
    let mut folder = lower.as_str();
    while let Some(cut) = folder.rfind('/') {
        folder = &folder[..cut];
        let candidate = format!("{folder}.xml");
        if descriptors_by_lower.contains_key(&candidate) && !result.contains(&candidate) {
            result.push(candidate);
        }
    }
    result
}

/// If `relative` belongs to a managed/common form (either its descriptor XML,
/// `Ext/Form.xml`, `Ext/Form/Module.bsl`, or another file under its folder),
/// returns `(canonical_form_descriptor_rel, is_module_bsl)`.
fn classify_form_file(
    relative: &str,
    descriptors_by_lower: &BTreeMap<String, (String, PathBuf)>,
) -> Option<(String, bool)> {
    let lower = relative.to_lowercase();
    if let Some(stem) = lower.strip_suffix("/ext/form/module.bsl") {
        let candidate = format!("{stem}.xml");
        if let Some((canonical, _)) = descriptors_by_lower.get(&candidate) {
            if is_form_descriptor_path(&candidate) {
                return Some((canonical.clone(), true));
            }
        }
        return None;
    }
    if is_form_descriptor_path(&lower) {
        if let Some((canonical, _)) = descriptors_by_lower.get(&lower) {
            return Some((canonical.clone(), false));
        }
    }
    let mut folder = lower.as_str();
    while let Some(cut) = folder.rfind('/') {
        folder = &folder[..cut];
        let candidate = format!("{folder}.xml");
        if is_form_descriptor_path(&candidate) {
            if let Some((canonical, _)) = descriptors_by_lower.get(&candidate) {
                return Some((canonical.clone(), false));
            }
        }
    }
    None
}

fn is_form_descriptor_path(lower_rel: &str) -> bool {
    if !lower_rel.ends_with(".xml") {
        return false;
    }
    let parts: Vec<&str> = lower_rel.split('/').collect();
    match parts.as_slice() {
        ["commonforms", _] => true,
        [.., "forms", _] => true,
        _ => false,
    }
}

fn normalize_relative_path(root: &Path, canonical_root: &Path, given: &str) -> Option<String> {
    let cleaned = given.replace('\\', "/");
    let given_path = PathBuf::from(&cleaned);
    let relative = if given_path.is_absolute() {
        match given_path
            .strip_prefix(root)
            .or_else(|_| given_path.strip_prefix(canonical_root))
        {
            Ok(rel) => rel.to_path_buf(),
            Err(_) => fs::canonicalize(&given_path)
                .ok()?
                .strip_prefix(canonical_root)
                .ok()?
                .to_path_buf(),
        }
    } else {
        given_path
    };

    let mut parts = Vec::new();
    for component in relative.components() {
        match component {
            Component::Normal(part) => parts.push(part.to_string_lossy().into_owned()),
            Component::CurDir => {}
            Component::ParentDir => {
                parts.pop()?;
            }
            Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    (!parts.is_empty()).then(|| parts.join("/"))
}

fn top_level_descriptor_for(relative: &str) -> Option<String> {
    let mut segments = relative.split('/');
    let collection = segments.next()?;
    let second = segments.next()?;
    if collection.is_empty() || second.is_empty() {
        return None;
    }
    if segments.next().is_none() {
        if second.to_ascii_lowercase().ends_with(".xml") {
            Some(format!("{collection}/{second}"))
        } else {
            None
        }
    } else {
        let obj_name = second
            .strip_suffix(".xml")
            .or_else(|| second.strip_suffix(".XML"))
            .unwrap_or(second);
        Some(format!("{collection}/{obj_name}.xml"))
    }
}

fn replace_child_objects_section(text: &str, replacement: &str) -> Result<String> {
    if let Some(start) = text.find("<ChildObjects>") {
        let end = text[start..]
            .find("</ChildObjects>")
            .map(|rel| start + rel + "</ChildObjects>".len())
            .ok_or_else(|| anyhow!("Configuration.xml has unclosed <ChildObjects>"))?;
        let mut out = String::with_capacity(text.len());
        out.push_str(&text[..start]);
        out.push_str(replacement);
        out.push_str(&text[end..]);
        return Ok(out);
    }
    if let Some(start) = text.find("<ChildObjects/>") {
        let end = start + "<ChildObjects/>".len();
        let mut out = String::with_capacity(text.len() + replacement.len());
        out.push_str(&text[..start]);
        out.push_str(replacement);
        out.push_str(&text[end..]);
        return Ok(out);
    }
    if let Some(close_cfg) = text.rfind("</Configuration>") {
        let mut out = String::with_capacity(text.len() + replacement.len() + 8);
        out.push_str(&text[..close_cfg]);
        out.push('\t');
        out.push_str(replacement);
        out.push_str("\r\n");
        out.push_str(&text[close_cfg..]);
        return Ok(out);
    }
    bail!("Configuration.xml has no <ChildObjects> or </Configuration> tag")
}

fn escape_xml_text(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn escape_xml_attr(value: &str) -> String {
    escape_xml_text(value).replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(label: &str) -> Self {
            let nonce = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let path = std::env::temp_dir().join(format!(
                "ibcmd-rs-partial-cf-{label}-{}-{nonce}",
                std::process::id()
            ));
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn load_list_file_handles_utf8_bom_and_blank_lines() {
        let dir = TempDir::new("list");
        let list = dir.0.join("files.txt");
        let content = "\u{feff}Documents/Поступление.xml\r\n\r\n  Documents/Поступление/Ext/ManagerModule.bsl  \n";
        fs::write(&list, content.as_bytes()).unwrap();
        let entries = load_list_file(&list).unwrap();
        assert_eq!(
            entries,
            vec![
                "Documents/Поступление.xml",
                "Documents/Поступление/Ext/ManagerModule.bsl",
            ]
        );
    }

    #[test]
    fn build_slim_configuration_xml_keeps_order_and_appends_missing() {
        let orig = b"\xef\xbb\xbf<?xml version=\"1.0\" encoding=\"UTF-8\"?>\r\n\
<MetaDataObject xmlns=\"http://v8.1c.ru/8.3/MDClasses\" version=\"2.21\">\r\n\
\t<Configuration uuid=\"25ea19e4-7476-430d-8023-72c3c055fff8\">\r\n\
\t\t<Properties><Name>\xd0\x9a\xd0\xbe\xd0\xbd\xd1\x84</Name></Properties>\r\n\
\t\t<ChildObjects>\r\n\
\t\t\t<Language>\xd0\xa0\xd1\x83\xd1\x81\xd1\x81\xd0\xba\xd0\xb8\xd0\xb9</Language>\r\n\
\t\t\t<Catalog>\xd0\x9d\xd0\xbe\xd0\xbc\xd0\xb5\xd0\xbd\xd0\xba\xd0\xbb\xd0\xb0\xd1\x82\xd1\x83\xd1\x80\xd0\xb0</Catalog>\r\n\
\t\t\t<Document>\xd0\x9f\xd0\xbe\xd1\x81\xd1\x82\xd1\x83\xd0\xbf\xd0\xbb\xd0\xb5\xd0\xbd\xd0\xb8\xd0\xb5</Document>\r\n\
\t\t</ChildObjects>\r\n\
\t</Configuration>\r\n\
</MetaDataObject>";
        let mut allowed = BTreeSet::new();
        allowed.insert(("Language".to_owned(), "Русский".to_owned()));
        allowed.insert(("Document".to_owned(), "Поступление".to_owned()));
        allowed.insert(("CommonModule".to_owned(), "Новый".to_owned()));

        let slim = build_slim_configuration_xml(orig, &allowed).unwrap();
        assert!(slim.starts_with(b"\xef\xbb\xbf"));
        let text = std::str::from_utf8(&slim[3..]).unwrap();
        assert!(text.contains("<Language>Русский</Language>"));
        assert!(text.contains("<Document>Поступление</Document>"));
        assert!(text.contains("<CommonModule>Новый</CommonModule>"));
        assert!(!text.contains("Номенклатура"));
        let lang_pos = text.find("<Language>Русский</Language>").unwrap();
        let doc_pos = text.find("<Document>Поступление</Document>").unwrap();
        assert!(lang_pos < doc_pos);
    }

    #[test]
    fn slim_object_child_descriptors_keeps_attributes_and_only_selected_forms() {
        let orig = "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?>\r\n\
<MetaDataObject xmlns=\"http://v8.1c.ru/8.3/MDClasses\" version=\"2.21\">\r\n\
\t<Catalog uuid=\"e8f61b26-9321-4987-a964-40365fd5ad90\">\r\n\
\t\t<Properties><Name>Карты</Name></Properties>\r\n\
\t\t<ChildObjects>\r\n\
\t\t\t<Attribute uuid=\"11111111-1111-4111-8111-111111111111\"><Properties><Name>КодКарты</Name></Properties></Attribute>\r\n\
\t\t\t<Form>ФормаСписка</Form>\r\n\
\t\t\t<Form>ФормаВыбора</Form>\r\n\
\t\t\t<Form>ФормаЭлемента</Form>\r\n\
\t\t\t<Template>МакетПечати</Template>\r\n\
\t\t</ChildObjects>\r\n\
\t</Catalog>\r\n\
</MetaDataObject>";
        let selected = BTreeSet::from([
            "catalogs/карты.xml".to_owned(),
            "catalogs/карты/forms/формаэлемента.xml".to_owned(),
        ]);
        let slim = slim_object_child_descriptors(orig.as_bytes(), "Catalogs/Карты.xml", &selected)
            .unwrap()
            .expect("expected unselected forms/templates to be stripped");
        assert!(slim.starts_with(b"\xef\xbb\xbf"));
        let text = std::str::from_utf8(&slim[3..]).unwrap();
        assert!(text.contains("<Name>КодКарты</Name>"));
        assert!(text.contains("<Form>ФормаЭлемента</Form>"));
        assert!(!text.contains("ФормаСписка"));
        assert!(!text.contains("ФормаВыбора"));
        assert!(!text.contains("МакетПечати"));
    }

    #[test]
    fn render_merge_settings_xml_protects_root_and_targets_form_module() {
        let selection = PartialSelection {
            selected_files: vec!["Catalogs/Карты/Forms/ФормаЭлемента/Ext/Form/Module.bsl".to_owned()],
            explicit_top_level: BTreeSet::from(["Catalogs/Карты.xml".to_owned()]),
            compiled_top_level: BTreeSet::from([
                "Catalogs/Карты.xml".to_owned(),
                "Languages/Русский.xml".to_owned(),
            ]),
            selected_descriptors: Vec::new(),
            configuration_name: "УАТ".to_owned(),
            configuration_version: Some("2.1.2.1".to_owned()),
            configuration_vendor: Some("1С-Рарус".to_owned()),
            implicit_default_language: Some("Language.Русский".to_owned()),
            explicit_root_xml: false,
            explicit_root_ext_properties: BTreeSet::new(),
            include_parent_configurations: false,
            form_module_only_descriptors: BTreeSet::from([
                "Catalogs/Карты/Forms/ФормаЭлемента.xml".to_owned(),
            ]),
            form_module_only_full_names: vec!["Catalog.Карты.Form.ФормаЭлемента".to_owned()],
        };
        let xml = render_merge_settings_xml(&selection);
        assert!(xml.starts_with('\u{feff}'));
        assert!(xml.contains("<Version>2.1.2.1</Version>"));
        assert!(xml.contains("<Vendor>1С-Рарус</Vendor>"));
        assert!(xml.contains("<Configuration>"));
        assert!(xml.contains("<Property name=\"ManagedApplicationModule\">"));
        assert!(xml.contains("<Property name=\"DefaultRoles\">"));
        assert!(xml.contains("fullNameInSecondConfiguration=\"Language.Русский\""));
        assert!(xml.contains("fullName=\"Catalog.Карты.Form.ФормаЭлемента\""));
        assert!(xml.contains("<FormModule>\r\n\t\t\t\t\t\t<MergeRule>GetFromSecondConfiguration</MergeRule>"));
    }

    #[test]
    fn resolve_partial_selection_only_includes_touched_form_not_siblings() {
        let dir = TempDir::new("resolve");
        let root = &dir.0;
        fs::create_dir_all(root.join("Languages")).unwrap();
        fs::create_dir_all(root.join("Catalogs/Карты/Forms/ФормаЭлемента/Ext/Form")).unwrap();
        fs::create_dir_all(root.join("Catalogs/Карты/Forms/ФормаСписка/Ext/Form")).unwrap();
        fs::create_dir_all(root.join("Catalogs/Карты/Forms/ФормаВыбора/Ext/Form")).unwrap();
        fs::create_dir_all(root.join("Ext")).unwrap();

        fs::write(
            root.join("Configuration.xml"),
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
             <MetaDataObject xmlns=\"http://v8.1c.ru/8.3/MDClasses\" version=\"2.21\">\
             <Configuration uuid=\"25ea19e4-7476-430d-8023-72c3c055fff8\">\
             <Properties><Name>Конф</Name><Version>1.0</Version><DefaultLanguage>Language.Русский</DefaultLanguage></Properties>\
             <ChildObjects><Language>Русский</Language><Catalog>Карты</Catalog></ChildObjects>\
             </Configuration></MetaDataObject>",
        )
        .unwrap();
        fs::write(root.join("Languages/Русский.xml"), "<x/>").unwrap();
        fs::write(root.join("Catalogs/Карты.xml"), "<x/>").unwrap();
        fs::write(root.join("Catalogs/Карты/Forms/ФормаЭлемента.xml"), "<x/>").unwrap();
        fs::write(root.join("Catalogs/Карты/Forms/ФормаЭлемента/Ext/Form/Module.bsl"), "//").unwrap();
        fs::write(root.join("Catalogs/Карты/Forms/ФормаСписка.xml"), "<x/>").unwrap();
        fs::write(root.join("Catalogs/Карты/Forms/ФормаВыбора.xml"), "<x/>").unwrap();
        fs::write(root.join("Ext/ManagedApplicationModule.bsl"), "//").unwrap();
        fs::write(root.join("ConfigDumpInfo.xml"), "<ConfigDumpInfo/>").unwrap();

        let descriptors = vec![
            root.join("Configuration.xml"),
            root.join("Languages/Русский.xml"),
            root.join("Catalogs/Карты.xml"),
            root.join("Catalogs/Карты/Forms/ФормаЭлемента.xml"),
            root.join("Catalogs/Карты/Forms/ФормаСписка.xml"),
            root.join("Catalogs/Карты/Forms/ФормаВыбора.xml"),
        ];

        // Editing only ФормаЭлемента/Ext/Form/Module.bsl selects ONLY ФормаЭлемента, NOT ФормаСписка or ФормаВыбора.
        let sel = resolve_partial_selection(
            root,
            &descriptors,
            &[
                "ConfigDumpInfo.xml".to_owned(),
                r"Catalogs\Карты\Forms\ФормаЭлемента\Ext\Form\Module.bsl".to_owned(),
            ],
        )
        .unwrap();
        assert_eq!(sel.configuration_name, "Конф");
        assert_eq!(sel.configuration_version.as_deref(), Some("1.0"));
        assert!(!sel.explicit_root_xml);
        assert!(sel.selected_descriptors.contains(&root.join("Catalogs/Карты.xml")));
        assert!(sel.selected_descriptors.contains(&root.join("Catalogs/Карты/Forms/ФормаЭлемента.xml")));
        assert!(!sel.selected_descriptors.contains(&root.join("Catalogs/Карты/Forms/ФормаСписка.xml")));
        assert!(!sel.selected_descriptors.contains(&root.join("Catalogs/Карты/Forms/ФормаВыбора.xml")));
        assert!(sel.form_module_only_descriptors.contains("Catalogs/Карты/Forms/ФормаЭлемента.xml"));

        // Root module records ManagedApplicationModule in explicit_root_ext_properties.
        let root_sel = resolve_partial_selection(
            root,
            &descriptors,
            &["Ext/ManagedApplicationModule.bsl".to_owned()],
        )
        .unwrap();
        assert!(!root_sel.explicit_root_xml);
        assert!(root_sel.explicit_root_ext_properties.contains("ManagedApplicationModule"));
        assert!(!root_sel.include_parent_configurations);

        // Escaping / missing paths are rejected.
        assert!(resolve_partial_selection(root, &descriptors, &["../outside.xml".to_owned()]).is_err());
        assert!(resolve_partial_selection(root, &descriptors, &["Catalogs/Нет.xml".to_owned()]).is_err());
    }
}
