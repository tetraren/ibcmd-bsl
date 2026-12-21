use std::{
    collections::BTreeMap,
    fs,
    io::Read,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::atomic::{AtomicUsize, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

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
        let path = std::env::temp_dir().join(format!("ibcmd-fork-stream-{tag}-{nonce}"));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn fixture_cf() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/external/home_page/one_column/input.cf")
}

fn collect_tree(root: &Path) -> BTreeMap<String, Vec<u8>> {
    fn walk(base: &Path, dir: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
        for entry in fs::read_dir(dir).unwrap() {
            let entry = entry.unwrap();
            let path = entry.path();
            if path.is_dir() {
                walk(base, &path, out);
            } else {
                let rel = path
                    .strip_prefix(base)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/");
                out.insert(rel, fs::read(&path).unwrap());
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(root, root, &mut out);
    out
}

#[test]
fn stream_stdout_matches_disk_export_byte_for_byte() {
    let cf = fixture_cf();
    assert!(cf.is_file(), "missing fixture {}", cf.display());
    let temp = TempDir::new("parity");
    let disk_dir = temp.0.join("disk");
    let stream_dummy = temp.0.join("never-materialized");

    let disk_out = Command::new(env!("CARGO_BIN_EXE_ibcmd-bsl"))
        .args([
            "cf",
            "export",
            cf.to_str().unwrap(),
            disk_dir.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        disk_out.status.success(),
        "disk export failed: {}",
        String::from_utf8_lossy(&disk_out.stderr)
    );
    let expected = collect_tree(&disk_dir);
    assert!(!expected.is_empty());

    let stream_out = Command::new(env!("CARGO_BIN_EXE_ibcmd-bsl"))
        .args([
            "cf",
            "export",
            "--stream-stdout",
            cf.to_str().unwrap(),
            stream_dummy.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        stream_out.status.success(),
        "stream export failed: {}",
        String::from_utf8_lossy(&stream_out.stderr)
    );
    assert!(
        !stream_dummy.exists(),
        "stream export must not materialize output directory"
    );

    let mut cursor = stream_out.stdout.as_slice();
    let mut seen = BTreeMap::new();
    let mut report: Option<Value> = None;
    while !cursor.is_empty() {
        let kind = cursor[0];
        cursor = &cursor[1..];
        match kind {
            1 => {
                let path_len = u32::from_le_bytes(cursor[..4].try_into().unwrap()) as usize;
                cursor = &cursor[4..];
                let rel = std::str::from_utf8(&cursor[..path_len]).unwrap().to_owned();
                cursor = &cursor[path_len..];
                let data_len = u64::from_le_bytes(cursor[..8].try_into().unwrap()) as usize;
                cursor = &cursor[8..];
                let payload = cursor[..data_len].to_vec();
                cursor = &cursor[data_len..];
                seen.insert(rel, payload);
            }
            2 => {
                let json_len = u32::from_le_bytes(cursor[..4].try_into().unwrap()) as usize;
                cursor = &cursor[4..];
                let val: Value = serde_json::from_slice(&cursor[..json_len]).unwrap();
                cursor = &cursor[json_len..];
                report = Some(val);
            }
            other => panic!("unexpected frame kind {other}"),
        }
    }

    assert_eq!(seen, expected);
    let report = report.expect("expected final JSON report frame (kind=2)");
    assert_eq!(report["ok"], Value::Bool(true));
}

#[test]
fn stream_stdout_fails_closed_on_broken_pipe() {
    let cf = fixture_cf();
    let temp = TempDir::new("broken-pipe");
    let stream_dummy = temp.0.join("never-materialized");

    let mut child = Command::new(env!("CARGO_BIN_EXE_ibcmd-bsl"))
        .args([
            "cf",
            "export",
            "--stream-stdout",
            cf.to_str().unwrap(),
            stream_dummy.to_str().unwrap(),
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();

    // Read a single byte (or close immediately) and drop stdout pipe to trigger broken pipe.
    if let Some(mut stdout) = child.stdout.take() {
        let mut one = [0u8; 1];
        let _ = stdout.read(&mut one);
        drop(stdout);
    }

    let status = child.wait().unwrap();
    assert!(
        !status.success(),
        "process must fail non-zero when consumer closes stdout pipe"
    );
}
