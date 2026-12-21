//! Read-only CLI inspection and verification for 1C 8.3.8 file infobases (`1Cv8.1CD`).

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use clap::{Args, Subcommand};
use ibcmd_filedb::{CONFIG_TABLES, FileDb};
use serde::Serialize;

#[derive(Debug, Args)]
pub struct FiledbArgs {
    #[command(subcommand)]
    pub command: FiledbCommands,
}

#[derive(Debug, Subcommand)]
pub enum FiledbCommands {
    /// Inspect a file infobase (`1Cv8.1CD` or its directory) without modifying it.
    Inspect(FiledbPathArgs),
    /// Verify every configuration table's B-tree index against its stored rows.
    Verify(FiledbPathArgs),
}

#[derive(Debug, Args)]
pub struct FiledbPathArgs {
    /// Path to `1Cv8.1CD` or the directory containing it.
    pub path: PathBuf,
}

#[derive(Debug, Serialize)]
struct ConfigTableSummary {
    name: String,
    rows: usize,
    bytes: u64,
}

#[derive(Debug, Serialize)]
struct ExtensionSummary {
    name: String,
    order: u32,
    purpose: u32,
    scope: u32,
    zipped_info_bytes: usize,
    used_in_distributed_infobase: bool,
}

#[derive(Debug, Serialize)]
struct InspectReport {
    schema_version: u32,
    command: &'static str,
    ok: bool,
    path: String,
    locale: String,
    page_size: usize,
    page_count: u32,
    table_count: usize,
    tables: Vec<String>,
    config_tables: Vec<ConfigTableSummary>,
    extensions: Vec<ExtensionSummary>,
}

#[derive(Debug, Serialize)]
struct VerifyTableReport {
    name: String,
    rows: usize,
    bytes: u64,
    index_keys: usize,
    ok: bool,
}

#[derive(Debug, Serialize)]
struct VerifyReport {
    schema_version: u32,
    command: &'static str,
    ok: bool,
    path: String,
    locale: String,
    page_size: usize,
    page_count: u32,
    config_tables: Vec<VerifyTableReport>,
}

pub fn run(args: FiledbArgs) -> Result<()> {
    match args.command {
        FiledbCommands::Inspect(path_args) => {
            let report = inspect(&path_args.path)?;
            println!("{}", serde_json::to_string_pretty(&report)?);
            Ok(())
        }
        FiledbCommands::Verify(path_args) => {
            let report = verify(&path_args.path)?;
            println!("{}", serde_json::to_string_pretty(&report)?);
            Ok(())
        }
    }
}

fn inspect(path: &Path) -> Result<InspectReport> {
    let mut db =
        FileDb::open(path).with_context(|| format!("failed to open 1CD `{}`", path.display()))?;
    let locale = db.locale().to_owned();
    let page_size = db.page_size();
    let page_count = db.page_count();
    let mut tables: Vec<String> = db.tables().map(|t| t.name.clone()).collect();
    tables.sort();

    let mut config_tables = Vec::new();
    for table in CONFIG_TABLES {
        if db.table(table).is_none() {
            continue;
        }
        let rows = db
            .config_rows(table)
            .with_context(|| format!("failed to read config table `{table}`"))?;
        let bytes: u64 = rows.iter().map(|r| r.binary.len() as u64).sum();
        config_tables.push(ConfigTableSummary {
            name: table.to_owned(),
            rows: rows.len(),
            bytes,
        });
    }

    let extensions = match db.extension_registry() {
        Ok(rows) => rows
            .into_iter()
            .map(|r| ExtensionSummary {
                name: r.name,
                order: r.order,
                purpose: r.purpose,
                scope: r.scope,
                zipped_info_bytes: r.zipped_info.len(),
                used_in_distributed_infobase: r.used_in_distributed_infobase,
            })
            .collect(),
        Err(_) => Vec::new(),
    };

    Ok(InspectReport {
        schema_version: 1,
        command: "filedb.inspect",
        ok: true,
        path: path.display().to_string(),
        locale,
        page_size,
        page_count,
        table_count: tables.len(),
        tables,
        config_tables,
        extensions,
    })
}

fn verify(path: &Path) -> Result<VerifyReport> {
    let mut db =
        FileDb::open(path).with_context(|| format!("failed to open 1CD `{}`", path.display()))?;
    let locale = db.locale().to_owned();
    let page_size = db.page_size();
    let page_count = db.page_count();

    let mut config_tables = Vec::new();
    for table in CONFIG_TABLES {
        if db.table(table).is_none() {
            continue;
        }
        let rows = db
            .config_rows(table)
            .with_context(|| format!("failed to read config table `{table}`"))?;
        let bytes: u64 = rows.iter().map(|r| r.binary.len() as u64).sum();
        let index_keys = db
            .verify_index(table)
            .with_context(|| format!("index verification failed for `{table}`"))?;
        config_tables.push(VerifyTableReport {
            name: table.to_owned(),
            rows: rows.len(),
            bytes,
            index_keys,
            ok: true,
        });
    }

    Ok(VerifyReport {
        schema_version: 1,
        command: "filedb.verify",
        ok: true,
        path: path.display().to_string(),
        locale,
        page_size,
        page_count,
        config_tables,
    })
}
