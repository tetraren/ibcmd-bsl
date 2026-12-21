//! File-backed descriptor and bounded encoder for a declared vendor parent CF.
//! The caller owns the uncommitted spool and publication. No storage cap changes.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, bail, ensure};
use flate2::{Compression, write::DeflateEncoder};
use sha2::{Digest, Sha256};
use uuid::Uuid;

type Hash = [u8; 32];

// A dedicated vendor source and spool budget, not a relaxation of the normal
// XML nor the storage payload limits. Format15 separately checks final layout.
const VENDOR_PARENT_BUDGET: u64 = ibcmd_v8::format15::SENTINEL as u64;

#[derive(Default)]
pub(crate) struct DeferredVendorParents {
    sources: Vec<ParentSource>,
}

impl DeferredVendorParents {
    pub(crate) fn discover(root: &Path) -> Result<Self> {
        Self::discover_over(root, ibcmd_xml::source_tree::MAX_SOURCE_FILE_BYTES as u64)
    }

    fn discover_over(root: &Path, ordinary_limit: u64) -> Result<Self> {
        let path = root.join("Ext").join("ParentConfigurations");
        match fs::symlink_metadata(&path) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(error) => return Err(error.into()),
            Ok(meta) => ensure!(meta.is_dir() && !reject_redirect(&meta),
                                "unsafe vendor parent directory {}", path.display()),
        }
        ensure_regular_directory(root)?;
        ensure_regular_directory(&root.join("Ext"))?;
        let root = fs::canonicalize(root)?;
        let path = root.join("Ext").join("ParentConfigurations");
        let mut oversized = BTreeMap::new();
        let mut bytes = 0_u64;
        for item in fs::read_dir(&path)? {
            let item = item?;
            let candidate = item.path();
            if !candidate.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("cf")) {
                continue;
            }
            let meta = fs::symlink_metadata(&candidate)?;
            ensure!(meta.is_file() && !reject_redirect(&meta),
                    "unsafe vendor parent source {}", candidate.display());
            if meta.len() > ordinary_limit {
                let name = candidate.file_stem().and_then(|stem| stem.to_str())
                    .context("vendor parent filename is not UTF-8")?;
                checked_parent_name(name)?;
                ensure!(candidate.extension().and_then(|ext| ext.to_str()) == Some("cf"),
                        "oversize vendor parent extension is not exactly .cf");
                ensure!(oversized.insert(name.to_owned(), meta.len()).is_none(),
                        "duplicate oversized vendor parent {name}");
                bytes = bytes.checked_add(meta.len()).context("vendor parent byte counter overflow")?;
                ensure!(bytes <= VENDOR_PARENT_BUDGET, "aggregate vendor parent source limit exceeded");
            }
        }
        if oversized.is_empty() {
            return Ok(Self::default());
        }
        let cfg = open_exact_file(&root.join("Configuration.xml"))?;
        let len = cfg.metadata()?.len();
        ensure!(len <= ibcmd_xml::source_tree::MAX_SOURCE_FILE_BYTES as u64, "Configuration.xml exceeds ordinary asset limit");
        let mut xml = Vec::new();
        cfg.take(len + 1).read_to_end(&mut xml)?;
        ensure!(xml.len() as u64 == len, "Configuration.xml changed length");
        let facts = crate::metadata_model::root::configuration_facts(&xml)?;
        let configuration = Uuid::parse_str(&facts.uuid)?;
        let mut sources = Vec::new();
        for (name, length) in oversized {
            let source = ParentSource::capture(&root, configuration, &name, VENDOR_PARENT_BUDGET)?;
            ensure!(source.length == length, "vendor parent length changed during discovery {name}");
            sources.push(source);
        }
        Ok(Self { sources })
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.sources.is_empty()
    }

    pub(crate) fn ids(&self) -> BTreeSet<String> {
        self.sources.iter().map(|source| source.body_id.clone()).collect()
    }

    pub(crate) fn inventory_lengths(
        &self,
    ) -> Result<BTreeMap<ibcmd_xml::source_tree::SourcePath, usize>> {
        self.sources.iter().map(|source| {
            use ibcmd_xml::source_tree::SourcePath;
            let path = SourcePath::new(format!("Ext/ParentConfigurations/{}", source.filename))?;
            Ok((path, usize::try_from(source.length)?))
        }).collect()
    }

    /// Spool only after the ordinary configuration rows compiled successfully.
    pub(crate) fn spool_at(&self, destination: &Path) -> Result<VendorParentSpools> {
        let dir = destination.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
        let mut guard = VendorParentSpools { files: Vec::new(), rows: Vec::new() };
        let mut remaining = VENDOR_PARENT_BUDGET;
        for source in &self.sources {
            let path = dir.join(format!(".ibcmd-vendor-parent-{}.spool", Uuid::new_v4()));
            let mut options = OpenOptions::new();
            options.read(true).write(true).create_new(true);
            #[cfg(windows)]
            {
                use std::os::windows::fs::OpenOptionsExt;
                options.share_mode(1);
            }
            let mut output = options.open(&path).with_context(|| format!("create spool {}", path.display()))?;
            guard.files.push(path);
            let data = source.encode(&mut output, remaining)?;
            output.sync_all()?;
            remaining -= data.length;
            guard.rows.push(ibcmd_cf::bootstrap::BootstrapFileParent {
                key: ibcmd_core::storage::StorageKey::new(&source.body_id)?,
                spool: output,
                packed_len: data.length,
                packed_sha256: data.sha256,
            });
        }
        Ok(guard)
    }
}

pub(crate) struct VendorParentSpools {
    files: Vec<PathBuf>,
    rows: Vec<ibcmd_cf::bootstrap::BootstrapFileParent>,
}

impl VendorParentSpools {
    pub(crate) fn take_rows(&mut self) -> Vec<ibcmd_cf::bootstrap::BootstrapFileParent> {
        std::mem::take(&mut self.rows)
    }
}

impl Drop for VendorParentSpools {
    fn drop(&mut self) {
        self.rows.clear();
        for path in &self.files {
            // Only files this operation created exclusively, never a directory.
            let _ = fs::remove_file(path);
        }
    }
}


#[derive(Debug)]
pub(super) struct ParentSource {
    root: PathBuf,
    filename: String,
    list_sha256: Hash,
    pub body_id: String,
    pub source_path: PathBuf,
    pub length: u64,
    pub sha256: Hash,
}

#[derive(Debug, Eq, PartialEq)]
pub(super) struct PackedParent {
    pub length: u64,
    pub sha256: Hash,
}

impl ParentSource {
    /// Resolve an exact filename against a complete native ownership list.
    /// Capture length and SHA from a bounded read; do not retain source bytes.
    pub(super) fn capture(
        root: &Path,
        configuration: Uuid,
        name: &str,
        source_limit: u64,
    ) -> Result<Self> {
        ensure_regular_directory(root)?;
        let root = fs::canonicalize(root)?;
        let filename = format!("{}.cf", checked_parent_name(name)?);
        let (list, list_sha256) = read_parent_list(&root)?;
        let parent = declared_parent(&list, name)?;
        let source_path = root.join("Ext").join("ParentConfigurations").join(&filename);
        let mut source = open_parent(&root, &source_path)?;
        let length = source.metadata()?.len();
        ensure!(length <= source_limit, "oversize owned parent {}", source_path.display());
        let sha256 = fingerprint_copy(&mut source, &mut io::sink(), length)
            .with_context(|| format!("snapshot parent {}", source_path.display()))?;
        Ok(Self {
            root,
            filename,
            list_sha256,
            body_id: format!("{configuration}.{parent}"),
            source_path,
            length,
            sha256,
        })
    }

    /// Read the same owned file and write two nested raw-DEFLATE streams.
    /// The sink must be an unpublished scratch file: discard it on any error.
    pub(super) fn encode(&self, spool: &mut impl Write, packed_limit: u64) -> Result<PackedParent> {
        let (_, actual_list_sha256) = read_parent_list(&self.root)?;
        ensure!(
            actual_list_sha256 == self.list_sha256,
            "vendor ownership list changed before encoding {}",
            self.filename
        );
        let mut source = open_parent(&self.root, &self.source_path)?;
        ensure!(
            source.metadata()?.len() == self.length,
            "parent length changed before encoding {}",
            self.filename
        );
        let packed = BoundedPackedWriter {
            spool,
            limit: packed_limit,
            written: 0,
            hasher: Sha256::new(),
        };
        let outer = DeflateEncoder::new(packed, Compression::default());
        let mut inner = DeflateEncoder::new(outer, Compression::default());
        let observed = fingerprint_copy(&mut source, &mut inner, self.length)?;
        ensure!(
            observed == self.sha256,
            "parent SHA-256 changed before publication {}",
            self.filename
        );
        let mut packed = inner.finish()?.finish()?;
        packed.flush()?;
        let (_, final_list_sha256) = read_parent_list(&self.root)?;
        ensure!(
            final_list_sha256 == self.list_sha256,
            "vendor ownership list changed during encoding {}",
            self.filename
        );
        Ok(PackedParent {
            length: packed.written,
            sha256: packed.hasher.finalize().into(),
        })
    }
}

fn checked_parent_name(name: &str) -> Result<&str> {
    ensure!(
        !name.is_empty()
            && name != "."
            && name != ".."
            && !name.contains(['/', '\\', ':', '\0'])
            && !name.ends_with([' ', '.']),
        "unsafe vendor parent filename {name:?}"
    );
    Ok(name)
}

fn declared_parent(list: &[u8], name: &str) -> Result<Uuid> {
    let parents = super::parse_parent_configuration_list(list)?;
    let mut names = std::collections::BTreeSet::new();
    let mut found = None;
    for (id, declared) in parents {
        let declared = checked_parent_name(&declared)?;
        ensure!(
            names.insert(declared.to_lowercase()),
            "ambiguous vendor parent filename {declared:?}"
        );
        if declared == name {
            found = Some(Uuid::parse_str(&id)?);
        }
    }
    found.with_context(|| format!("vendor parent {name:?} is not declared"))
}

fn reject_redirect(metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        metadata.is_symlink() || metadata.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    {
        metadata.is_symlink()
    }
}

fn ensure_regular_directory(path: &Path) -> Result<()> {
    let meta = fs::symlink_metadata(path)?;
    ensure!(
        meta.is_dir() && !reject_redirect(&meta),
        "unsafe parent directory {}",
        path.display()
    );
    Ok(())
}

fn open_parent(root: &Path, path: &Path) -> Result<File> {
    ensure_regular_directory(&root.join("Ext"))?;
    ensure_regular_directory(&root.join("Ext").join("ParentConfigurations"))?;
    open_exact_file(path)
}

fn read_parent_list(root: &Path) -> Result<(Vec<u8>, Hash)> {
    ensure_regular_directory(root)?;
    ensure_regular_directory(&root.join("Ext"))?;
    let file = open_exact_file(&root.join("Ext").join("ParentConfigurations.bin"))?;
    let length = file.metadata()?.len();
    ensure!(
        length <= ibcmd_xml::source_tree::MAX_SOURCE_FILE_BYTES as u64,
        "vendor ownership list exceeds the ordinary asset limit"
    );
    let mut bytes = Vec::new();
    file.take(length + 1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64 == length, "vendor ownership list changed length");
    let sha256 = Sha256::digest(&bytes).into();
    Ok((bytes, sha256))
}

fn open_exact_file(path: &Path) -> Result<File> {
    let metadata = fs::symlink_metadata(path)?;
    ensure!(
        metadata.is_file() && !reject_redirect(&metadata) && fs::canonicalize(path)? == path,
        "unsafe parent file {}",
        path.display()
    );
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(rustix::fs::OFlags::NOFOLLOW.bits() as i32);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.custom_flags(0x00200000).share_mode(1);
    }
    let file = options.open(path)?;
    let opened = file.metadata()?;
    ensure!(
        opened.is_file() && !reject_redirect(&opened) && fs::canonicalize(path)? == path,
        "unsafe opened parent file {}",
        path.display()
    );
    Ok(file)
}

fn fingerprint_copy(
    source: &mut impl Read,
    sink: &mut impl Write,
    expected: u64,
) -> Result<Hash> {
    let mut buffer = [0_u8; 64 * 1024];
    let mut hasher = Sha256::new();
    let mut remaining = expected;
    while remaining > 0 {
        let chunk = remaining.min(buffer.len() as u64) as usize;
        source
            .read_exact(&mut buffer[..chunk])
            .context("parent source shortened or could not be read")?;
        hasher.update(&buffer[..chunk]);
        sink.write_all(&buffer[..chunk])?;
        remaining -= chunk as u64;
    }
    match source.read_exact(&mut buffer[..1]) {
        Ok(()) => bail!("parent source grew beyond its declared length"),
        Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => {}
        Err(error) => return Err(error.into()),
    }
    Ok(hasher.finalize().into())
}

struct BoundedPackedWriter<W> {
    spool: W,
    limit: u64,
    written: u64,
    hasher: Sha256,
}

impl<W: Write> Write for BoundedPackedWriter<W> {
    fn write(&mut self, input: &[u8]) -> io::Result<usize> {
        if input.len() as u64 > self.limit - self.written {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "vendor parent packed spool limit exceeded",
            ));
        }
        let n = self.spool.write(input)?;
        self.hasher.update(&input[..n]);
        self.written += n as u64;
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.spool.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NAME: &str = "Fixture";
    const VENDOR: &str = "11111111-1111-1111-1111-111111111111";
    const OWNER: &str = "22222222-2222-2222-2222-222222222222";
    const LIST: &str = "{6,0,1,11111111-1111-1111-1111-111111111111,0,22222222-2222-2222-2222-222222222222,\"1.0\",\"Vendor\",\"Fixture\"}";

    struct Fixture(PathBuf);

    impl Fixture {
        fn create() -> Self {
            let root = std::env::temp_dir().join(format!("ibcmd-parent-spool-{}", Uuid::new_v4()));
            fs::create_dir(&root).unwrap();
            fs::create_dir(root.join("Ext")).unwrap();
            fs::create_dir(root.join("Ext").join("ParentConfigurations")).unwrap();
            fs::write(root.join("Ext").join("ParentConfigurations.bin"), LIST).unwrap();
            Self(root)
        }

        fn source(&self) -> PathBuf {
            self.0.join("Ext").join("ParentConfigurations").join("Fixture.cf")
        }

        fn snapshot(&self, cap: u64) -> Result<ParentSource> {
            ParentSource::capture(&self.0, Uuid::parse_str(OWNER).unwrap(), NAME, cap)
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_file(self.source());
            let _ = fs::remove_file(self.0.join("Configuration.xml"));
            let _ = fs::remove_file(self.0.join("Ext").join("ParentConfigurations.bin"));
            let _ = fs::remove_dir(self.0.join("Ext").join("ParentConfigurations"));
            let _ = fs::remove_dir(self.0.join("Ext"));
            let _ = fs::remove_dir(&self.0);
        }
    }

    #[test]
    fn file_parent_descriptor_and_spool_return_independent_plain_and_packed_hashes() {
        let f = Fixture::create();
        let data = (0..131_081).map(|i| (i % 253) as u8).collect::<Vec<_>>();
        fs::write(f.source(), &data).unwrap();
        let source = f.snapshot(data.len() as u64).unwrap();
        assert_eq!(source.body_id, format!("{OWNER}.{VENDOR}"));
        assert_eq!(source.length, data.len() as u64);
        assert_eq!(source.sha256, Hash::from(Sha256::digest(&data)));
        let mut spool = Vec::new();
        let packed = source.encode(&mut spool, 16 * 1024).unwrap();
        assert_eq!(packed.length, spool.len() as u64);
        assert_eq!(packed.sha256, Hash::from(Sha256::digest(&spool)));
        let outer = crate::module_blob::inflate_raw(&spool).unwrap();
        assert_eq!(crate::module_blob::inflate_raw(&outer).unwrap(), data);
    }

    #[test]
    fn discovers_oversize_owner_and_spools_only_after_explicit_request() {
        let f = Fixture::create();
        fs::write(f.source(), &[1_u8; 129]).unwrap();
        let config = format!(r#"<MetaDataObject version="2.20"><Configuration uuid="{OWNER}"><Properties><Name>Fixture</Name><CompatibilityMode>Version8_3_24</CompatibilityMode></Properties><ChildObjects/></Configuration></MetaDataObject>"#);
        fs::write(f.0.join("Configuration.xml"), &config).unwrap();
        assert!(DeferredVendorParents::discover_over(&f.0, 129).unwrap().is_empty());
        let deferred = DeferredVendorParents::discover_over(&f.0, 128).unwrap();
        assert_eq!(deferred.ids(), BTreeSet::from([format!("{OWNER}.{VENDOR}")]));
        let inventory = deferred.inventory_lengths().unwrap();
        assert_eq!(
            inventory.iter().next().map(|(p, n)| (p.as_str(), *n)),
            Some(("Ext/ParentConfigurations/Fixture.cf", 129)),
        );
        let (scanned, ordinary) = super::super::base_free_cf::scan_file_backed_xml_source(
            &f.0, &deferred,
        ).unwrap();
        assert_eq!(scanned.files, 3);
        assert_eq!(ordinary, (config.len() + LIST.len()) as u64);
        assert_eq!(scanned.bytes as u64, ordinary + 129);
        assert_eq!(fs::read_dir(&f.0).unwrap().count(), 2);
        let dst = f.0.join("disposable.cf");
        let mut extras = deferred.spool_at(&dst).unwrap();
        let row = extras.take_rows().pop().unwrap();
        assert_eq!(row.key.as_str(), format!("{OWNER}.{VENDOR}"));
        assert!(row.packed_len > 0);
        drop(row);
        drop(extras);
        assert_eq!(fs::read_dir(&f.0).unwrap().count(), 2);
        assert!(!dst.exists());
    }

    #[test]
    fn file_parent_descriptor_refuses_spill_undeclared_names_and_changed_sources() {
        let f = Fixture::create();
        fs::write(f.source(), b"first").unwrap();
        for name in ["Undeclared", "../Fixture", "Fixture:alternate"] {
            assert!(ParentSource::capture(&f.0, Uuid::parse_str(OWNER).unwrap(), name, 16).is_err());
        }
        assert!(f.snapshot(4).is_err());
        let source = f.snapshot(5).unwrap();
        assert!(source.encode(&mut Vec::new(), 1).is_err());
        fs::write(f.source(), b"other").unwrap();
        assert!(source.encode(&mut Vec::new(), 1024).unwrap_err().to_string().contains("SHA-256 changed"));
        fs::write(f.source(), b"larger").unwrap();
        assert!(source.encode(&mut Vec::new(), 1024).unwrap_err().to_string().contains("length changed"));
        let new_source = f.snapshot(32).unwrap();
        let modified = LIST.replace("\"1.0\"", "\"2.0\"");
        fs::write(f.0.join("Ext").join("ParentConfigurations.bin"), modified).unwrap();
        assert!(new_source.encode(&mut Vec::new(), 1024).unwrap_err().to_string().contains("ownership list changed"));
    }
}
