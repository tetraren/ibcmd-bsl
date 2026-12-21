//! Bounded disk inventory for compilers that consume their own payloads.
use super::*;
use std::{
    fs,
    io::{BufReader, Seek, SeekFrom},
    path::Path,
};

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub struct SourceInventory {
    pub files: usize,
    pub bytes: usize,
}

impl SourceInventory {
    /// Counts and inspects a full on-disk source tree without retaining its data.
    /// Opaque files are only statted; declared XML is inspected from a seekable
    /// stream. The compiler is responsible for opening its own payloads.
    pub fn scan(root: impl AsRef<Path>, limits: ReaderLimits) -> Result<Self, SourceTreeError> {
        Self::scan_with_owned_parent_lengths(root, limits, BTreeMap::new())
    }

    /// Inventory with explicitly validated file-backed vendor parents.
    ///
    /// The compiler must bind each entry to the native ownership list and
    /// capture and later recheck its SHA-256. The scanner still opens the exact
    /// regular path, checks its length, and counts it against the normal
    /// aggregate limit. Only explicitly listed direct parent CF paths can
    /// bypass the ordinary per-file cap; XML and unrelated assets cannot.
    pub fn scan_with_owned_parent_lengths(
        root: impl AsRef<Path>,
        limits: ReaderLimits,
        owned: BTreeMap<SourcePath, usize>,
    ) -> Result<Self, SourceTreeError> {
        let limits = limits.validate()?;
        for (path, length) in &owned {
            let exact_parent_file = path
                .as_str()
                .strip_prefix("Ext/ParentConfigurations/")
                .is_some_and(|leaf| {
                    !leaf.contains('/') && leaf.strip_suffix(".cf").is_some_and(|stem| !stem.is_empty())
                });
            if !exact_parent_file {
                return Err(SourceTreeError::UnsafePath(path.to_string()));
            }
            if *length > limits.total_bytes {
                return Err(SourceTreeError::TotalTooLarge);
            }
        }
        let root = root.as_ref();
        let mut scan = InventoryScan {
            limits,
            owned_parents: owned,
            paths: BTreeMap::new(),
            uuids: BTreeMap::new(),
            directories: 1,
            result: Self { files: 0, bytes: 0 },
        };
        scan.visit(root, root, 0)?;
        if let Some((missing, _)) = scan.owned_parents.into_iter().next() {
            return Err(SourceTreeError::UnsafePath(format!(
                "validated vendor parent is absent: {missing}"
            )));
        }
        Ok(scan.result)
    }
}

struct InventoryScan {
    limits: ReaderLimits,
    owned_parents: BTreeMap<SourcePath, usize>,
    paths: BTreeMap<String, SourcePath>,
    uuids: BTreeMap<ObjectUuid, SourcePath>,
    directories: usize,
    result: SourceInventory,
}

impl InventoryScan {
    fn visit(&mut self, root: &Path, directory: &Path, depth: usize) -> Result<(), SourceTreeError> {
        if depth > self.limits.depth {
            return Err(SourceTreeError::DepthExceeded);
        }
        let metadata = fs::symlink_metadata(directory)?;
        if !metadata.is_dir() || reader::redirect(&metadata) {
            return Err(SourceTreeError::UnsafePath(directory.display().to_string()));
        }
        let mut children = fs::read_dir(directory)?.collect::<Result<Vec<_>, _>>()?;
        children.sort_by_key(|entry| entry.file_name());
        for entry in children {
            let name = entry.file_name();
            let name = name
                .to_str()
                .ok_or_else(|| SourceTreeError::UnsafePath("non-UTF8 filename".into()))?;
            if name.contains('\\') {
                return Err(SourceTreeError::UnsafePath(name.into()));
            }
            let physical = entry.path();
            let relative = physical
                .strip_prefix(root)
                .ok()
                .and_then(Path::to_str)
                .ok_or_else(|| SourceTreeError::UnsafePath(physical.display().to_string()))?
                .replace('\\', "/");
            if !reader::parent_configuration_resource(&relative)
                && matches!(name, ".git" | "target" | ".idea" | ".vscode")
            {
                continue;
            }
            let path = SourcePath::new(relative)?;
            let folded = path.as_str().chars().flat_map(char::to_lowercase).collect::<String>();
            if let Some(previous) = self.paths.insert(folded, path.clone()) {
                return Err(SourceTreeError::PathConflict {
                    first: previous,
                    second: path,
                });
            }
            let metadata = fs::symlink_metadata(&physical)?;
            if reader::redirect(&metadata) {
                return Err(SourceTreeError::UnsafePath(physical.display().to_string()));
            }
            if metadata.is_dir() {
                self.directories += 1;
                if self.directories > self.limits.directories {
                    return Err(SourceTreeError::TooManyDirectories);
                }
                self.visit(root, &physical, depth + 1)?;
            } else if metadata.is_file() {
                self.visit_file(path, &physical)?;
            } else {
                return Err(SourceTreeError::UnsafePath(physical.display().to_string()));
            }
        }
        Ok(())
    }

    fn visit_file(&mut self, path: SourcePath, physical: &Path) -> Result<(), SourceTreeError> {
        self.result.files += 1;
        if self.result.files > self.limits.files {
            return Err(SourceTreeError::TooManyFiles);
        }
        let input = reader::strict_open(physical)?;
        let bytes = usize::try_from(input.metadata()?.len()).unwrap_or(usize::MAX);
        if let Some(expected) = self.owned_parents.remove(&path) {
            if bytes != expected {
                return Err(SourceTreeError::UnsafePath(format!(
                    "validated vendor parent changed length: {path} ({expected} -> {bytes})"
                )));
            }
        } else if bytes > self.limits.asset_bytes {
            return Err(SourceTreeError::AssetTooLarge { path, actual: bytes });
        }
        self.result.bytes = self.result.bytes.checked_add(bytes).ok_or(SourceTreeError::TotalTooLarge)?;
        if self.result.bytes > self.limits.total_bytes {
            return Err(SourceTreeError::TotalTooLarge);
        }
        let kind = reader::classify(path.as_str());
        if kind == SourceKind::Binary || !path.as_str().to_ascii_lowercase().ends_with(".xml") {
            return Ok(());
        }
        let mut input = BufReader::new(input);
        let root = crate::XmlReader::inspect_reader(&mut input).map_err(|error| SourceTreeError::Xml {
            path: path.clone(),
            message: error.to_string(),
        })?;
        let descriptor = matches!(kind, SourceKind::ConfigurationRoot | SourceKind::MetadataXml)
            || (kind == SourceKind::OtherXml
                && matches!(root.local(), "MetaDataObject" | "Configuration" | "DefinedType"));
        if descriptor {
            input.seek(SeekFrom::Start(0))?;
            if let Some(uuid) = reader::derive_uuid_from_reader(&path, input)?
                && let Some(previous) = self.uuids.insert(uuid, path.clone())
            {
                return Err(SourceTreeError::UuidConflict { uuid, first: previous, second: path });
            }
        }
        Ok(())
    }
}
