//! Fabric compatibility bridge for Weave profiles.
//!
//! Weave hosts NeoForge and runs Fabric mods through two unmodified components
//! downloaded from Modrinth at install time:
//!
//! * Sinytra Connector (MIT) — remaps Fabric jars and provides the Fabric
//!   loader runtime and Mixin support on NeoForge.
//! * Forgified Fabric API (Apache-2.0) — Fabric API on NeoForge, required by
//!   Connector on 1.21.1.
//!
//! Nothing is bundled. Each file is verified against the SHA-1 published by
//! Modrinth, and the chosen builds are recorded in `weave/bridge.json`.

use crate::mc::install::sha1_of;
use serde::Deserialize;
use std::path::{Path, PathBuf};

const API: &str = "https://api.modrinth.com/v2/project";
const USER_AGENT: &str = "WeaveLauncher/0.1 (https://github.com/Weave-ml/weave-launcher)";

#[derive(Deserialize)]
struct Version {
    version_number: String,
    #[serde(default)]
    status: String,
    files: Vec<VersionFile>,
}

#[derive(Deserialize)]
struct VersionFile {
    filename: String,
    url: String,
    #[serde(default)]
    primary: bool,
    hashes: Hashes,
}

#[derive(Deserialize)]
struct Hashes {
    sha1: String,
}

pub struct Installed {
    pub name: String,
    pub version: String,
    pub path: PathBuf,
}

/// Downloads the bridge jars into `mods_dir`, skipping files that already match
/// their published SHA-1.
pub async fn ensure(
    http: &reqwest::Client,
    mods_dir: &Path,
    minecraft: &str,
    progress: &(dyn Fn(&str) + Send + Sync),
) -> Result<Vec<Installed>, String> {
    tokio::fs::create_dir_all(mods_dir)
        .await
        .map_err(|e| format!("cannot create {}: {e}", mods_dir.display()))?;

    let mut installed = Vec::new();
    for (slug, label) in [
        ("connector", "Connector"),
        ("forgified-fabric-api", "Forgified Fabric API"),
    ] {
        progress(&format!("Fetching {label}"));
        let version = newest(http, slug, minecraft)
            .await?
            .ok_or_else(|| format!("no {label} build for Minecraft {minecraft}"))?;
        let file = version
            .files
            .iter()
            .find(|file| file.primary && file.filename.ends_with(".jar"))
            .or_else(|| version.files.iter().find(|file| file.filename.ends_with(".jar")))
            .ok_or_else(|| format!("{label} build has no jar"))?;
        let target = mods_dir.join(&file.filename);

        let current = tokio::fs::read(&target).await.ok();
        let current_ok = current
            .as_ref()
            .map(|bytes| sha1_of(bytes).eq_ignore_ascii_case(&file.hashes.sha1))
            .unwrap_or(false);
        if !current_ok {
            progress(&format!("Downloading {label} {}", version.version_number));
            let bytes = http
                .get(&file.url)
                .header(reqwest::header::USER_AGENT, USER_AGENT)
                .send()
                .await
                .map_err(|e| format!("{label} download failed: {e}"))?
                .error_for_status()
                .map_err(|e| format!("{label} download error: {e}"))?
                .bytes()
                .await
                .map_err(|e| format!("{label} download failed: {e}"))?;
            if !sha1_of(&bytes).eq_ignore_ascii_case(&file.hashes.sha1) {
                return Err(format!(
                    "{label} SHA-1 mismatch for {}; refusing to install it",
                    file.filename
                ));
            }
            tokio::fs::write(&target, &bytes)
                .await
                .map_err(|e| format!("cannot write {}: {e}", target.display()))?;
        }

        installed.push(Installed {
            name: label.to_string(),
            version: version.version_number,
            path: target,
        });
    }

    write_manifest(mods_dir, minecraft, &installed).await?;
    Ok(installed)
}

async fn newest(
    http: &reqwest::Client,
    slug: &str,
    minecraft: &str,
) -> Result<Option<Version>, String> {
    let mut url = reqwest::Url::parse(&format!("{API}/{slug}/version"))
        .map_err(|e| format!("bad Modrinth URL: {e}"))?;
    url.query_pairs_mut()
        .append_pair("game_versions", &format!("[\"{minecraft}\"]"))
        .append_pair("loaders", "[\"neoforge\"]");
    let versions: Vec<Version> = http
        .get(url)
        .header(reqwest::header::USER_AGENT, USER_AGENT)
        .send()
        .await
        .map_err(|e| format!("{slug} version list failed: {e}"))?
        .error_for_status()
        .map_err(|e| format!("{slug} version list error: {e}"))?
        .json()
        .await
        .map_err(|e| format!("{slug} version list invalid: {e}"))?;
    Ok(versions
        .into_iter()
        .find(|version| version.status.is_empty() || version.status == "listed"))
}

async fn write_manifest(
    mods_dir: &Path,
    minecraft: &str,
    installed: &[Installed],
) -> Result<(), String> {
    let Some(root) = mods_dir.parent() else {
        return Ok(());
    };
    let path = root.join("weave").join("bridge.json");
    if let Some(parent) = path.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
    }
    let components: Vec<serde_json::Value> = installed
        .iter()
        .map(|item| {
            serde_json::json!({
                "name": item.name,
                "version": item.version,
                "file": item.path.file_name().and_then(|name| name.to_str()).unwrap_or_default(),
            })
        })
        .collect();
    let json = serde_json::json!({ "minecraft": minecraft, "components": components });
    tokio::fs::write(
        &path,
        serde_json::to_vec_pretty(&json).map_err(|e| e.to_string())?,
    )
    .await
    .map_err(|e| format!("cannot write {}: {e}", path.display()))
}
