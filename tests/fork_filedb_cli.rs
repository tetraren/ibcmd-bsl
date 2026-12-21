use std::{
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicUsize, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

use flate2::read::GzDecoder;
use serde_json::Value;

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        static SEQ: AtomicUsize = AtomicUsize::new(0);
        let nonce = format!(
            "{}-{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        );
        let path = std::env::temp_dir().join(format!("ibcmd-fork-filedb-{tag}-{nonce}"));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn unpack_tiny_1cd(dir: &Path) -> PathBuf {
    let gz_path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/file-infobase/tiny.1CD.gz");
    let mut decoder = GzDecoder::new(File::open(&gz_path).unwrap());
    let mut raw = Vec::new();
    decoder.read_to_end(&mut raw).unwrap();
    let db_path = dir.join("1Cv8.1CD");
    fs::write(&db_path, raw).unwrap();
    db_path
}

#[test]
fn filedb_inspect_and_verify_read_only_cli() {
    let temp = TempDir::new("tiny");
    let db_path = unpack_tiny_1cd(&temp.0);
    let before = fs::read(&db_path).unwrap();

    let inspect_out = Command::new(env!("CARGO_BIN_EXE_ibcmd-bsl"))
        .args(["filedb", "inspect", db_path.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(
        inspect_out.status.success(),
        "filedb inspect failed: {}",
        String::from_utf8_lossy(&inspect_out.stderr)
    );
    let inspect_json: Value = serde_json::from_slice(&inspect_out.stdout).unwrap();
    assert_eq!(inspect_json["ok"], Value::Bool(true));
    assert_eq!(inspect_json["command"], Value::String("filedb.inspect".into()));
    assert!(inspect_json["table_count"].as_u64().unwrap() > 0);
    assert!(!inspect_json["config_tables"].as_array().unwrap().is_empty());

    let verify_out = Command::new(env!("CARGO_BIN_EXE_ibcmd-bsl"))
        .args(["filedb", "verify", db_path.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(
        verify_out.status.success(),
        "filedb verify failed: {}",
        String::from_utf8_lossy(&verify_out.stderr)
    );
    let verify_json: Value = serde_json::from_slice(&verify_out.stdout).unwrap();
    assert_eq!(verify_json["ok"], Value::Bool(true));
    assert_eq!(verify_json["command"], Value::String("filedb.verify".into()));
    assert!(!verify_json["config_tables"].as_array().unwrap().is_empty());

    // Confirm read-only behavior: the 1CD file is byte-for-byte unchanged.
    assert_eq!(fs::read(&db_path).unwrap(), before);
}

#[test]
fn filedb_inspect_fails_closed_on_missing_path() {
    let temp = TempDir::new("missing");
    let missing = temp.0.join("does-not-exist.1CD");
    let out = Command::new(env!("CARGO_BIN_EXE_ibcmd-bsl"))
        .args(["filedb", "inspect", missing.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(!out.status.success());
}
