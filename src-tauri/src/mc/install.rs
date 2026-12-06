use super::{library_file, native_jar, read_version_json, McPaths, VersionJson};
use flate2::read::GzDecoder;
use futures_util::stream::{self, StreamExt};
use serde::Deserialize;
use sha1::Digest;
use sha2::{Digest as Sha2Digest, Sha256};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

pub type Progress<'a> = &'a (dyn Fn(&str) + Send + Sync);

fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

pub fn sha1_of(bytes: &[u8]) -> String {
    let mut hasher = sha1::Sha1::new();
    hasher.update(bytes);
    hex(&hasher.finalize())
}

#[derive(Deserialize, Clone, Debug)]
pub struct Manifest {
    pub latest: Latest,
    pub versions: Vec<ManifestVersion>,
}

#[derive(Deserialize, Clone, Debug)]
pub struct Latest {
    pub release: String,
    pub snapshot: String,
}

#[derive(Deserialize, Clone, Debug)]
pub struct ManifestVersion {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub url: String,
    #[serde(default)]
    pub sha1: Option<String>,
}

#[derive(Deserialize, Clone, Debug)]
struct AssetIndexFile {
    #[serde(default)]
    objects: HashMap<String, AssetObject>,
}

#[derive(Deserialize, Clone, Debug)]
struct AssetObject {
    hash: String,
    #[serde(default)]
    size: u64,
}

pub async fn fetch_manifest(http: &reqwest::Client) -> Result<Manifest, String> {
    http.get("https://piston-meta.mojang.com/mc/game/version_manifest_v2.json")
        .send()
        .await
        .map_err(|e| format!("version manifest request failed: {e}"))?
        .error_for_status()
        .map_err(|e| format!("version manifest error: {e}"))?
        .json::<Manifest>()
        .await
        .map_err(|e| format!("version manifest parse failed: {e}"))
}

pub async fn download_to(
    http: &reqwest::Client,
    url: &str,
    dest: &Path,
    expected_sha1: Option<&str>,
) -> Result<u64, String> {
    // Fast path: a non-empty file is assumed complete. Every fresh download is hashed
    // before it is written, so this only skips re-hashing hundreds of jars per launch.
    if dest.exists() {
        if let Ok(meta) = tokio::fs::metadata(dest).await {
            if meta.len() > 0 {
                return Ok(meta.len());
            }
        }
    }
    if let Some(parent) = dest.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
    }
    let res = http
        .get(url)
        .send()
        .await
        .map_err(|e| format!("download failed ({url}): {e}"))?;
    if !res.status().is_success() {
        return Err(format!("download failed ({url}): HTTP {}", res.status()));
    }
    let bytes = res
        .bytes()
        .await
        .map_err(|e| format!("download read failed ({url}): {e}"))?;
    if let Some(expected) = expected_sha1 {
        let actual = sha1_of(&bytes);
        if actual != expected {
            return Err(format!("checksum mismatch for {url} (expected {expected}, got {actual})"));
        }
    }
    let tmp = dest.with_extension("part");
    tokio::fs::write(&tmp, &bytes)
        .await
        .map_err(|e| format!("cannot write {}: {e}", tmp.display()))?;
    tokio::fs::rename(&tmp, dest)
        .await
        .map_err(|e| format!("cannot finish {}: {e}", dest.display()))?;
    Ok(bytes.len() as u64)
}

async fn ensure_version_json(
    http: &reqwest::Client,
    paths: &McPaths,
    entry: &ManifestVersion,
) -> Result<VersionJson, String> {
    let path = paths.version_json_path(&entry.id);
    if !path.exists() || entry.sha1.is_none() {
        download_to(http, &entry.url, &path, entry.sha1.as_deref()).await?;
    }
    read_version_json(paths, &entry.id)
}

/// Downloads every library a version needs, including legacy native jars.
async fn ensure_libraries(
    http: &reqwest::Client,
    paths: &McPaths,
    libs: &[super::Library],
    progress: Progress<'_>,
) -> Result<(), String> {
    let mut jobs: Vec<(String, String, Option<String>)> = Vec::new();
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    for lib in libs {
        for job in [library_file(lib), native_jar(lib)].into_iter().flatten() {
            if seen.insert(job.0.clone()) {
                jobs.push(job);
            }
        }
    }
    let total = jobs.len();
    progress(&format!("Checking {total} libraries"));
    for (index, (rel, url, sha1)) in jobs.into_iter().enumerate() {
        let dest = paths.libraries().join(&rel);
        download_to(http, &url, &dest, sha1.as_deref())
            .await
            .map_err(|e| format!("library {rel}: {e}"))?;
        if index % 25 == 0 {
            progress(&format!("Libraries {}/{}", index + 1, total));
        }
    }
    Ok(())
}

pub async fn ensure_assets(
    http: &reqwest::Client,
    paths: &McPaths,
    version: &VersionJson,
    concurrency: usize,
    progress: Progress<'_>,
) -> Result<(), String> {
    let index_ref = match &version.asset_index {
        Some(index) => index.clone(),
        None => return Ok(()),
    };
    let index_path = paths.asset_indexes().join(format!("{}.json", index_ref.id));
    download_to(http, &index_ref.url, &index_path, index_ref.sha1.as_deref()).await?;
    let raw = tokio::fs::read(&index_path)
        .await
        .map_err(|e| format!("cannot read asset index: {e}"))?;
    let index: AssetIndexFile =
        serde_json::from_slice(&raw).map_err(|e| format!("asset index parse failed: {e}"))?;
    let objects = paths.asset_objects();
    let total = index.objects.len();
    progress(&format!("Checking {total} assets"));
    let done = Arc::new(AtomicU64::new(0));
    let client = http.clone();
    let root = objects.clone();

    let mut items: Vec<(String, u64)> = index
        .objects
        .values()
        .map(|o| (o.hash.clone(), o.size))
        .collect();
    items.sort();
    items.dedup();

    let mut tasks = stream::iter(items.into_iter().map(|(hash, size)| {
        let client = client.clone();
        let root = root.clone();
        let done = done.clone();
        async move {
            let prefix = &hash[..2.min(hash.len())];
            let dest = root.join(prefix).join(&hash);
            if dest.exists() {
                done.fetch_add(1, Ordering::Relaxed);
                return Ok::<u64, String>(size);
            }
            let url = format!("https://resources.download.minecraft.net/{prefix}/{hash}");
            download_to(&client, &url, &dest, Some(&hash)).await?;
            done.fetch_add(1, Ordering::Relaxed);
            Ok(size)
        }
    }))
    .buffer_unordered(concurrency.max(1));

    while let Some(result) = tasks.next().await {
        result?;
        let n = done.load(Ordering::Relaxed);
        if n % 200 == 0 {
            progress(&format!("Assets {n}/{total}"));
        }
    }
    Ok(())
}

/// Installs the vanilla base version (json, client jar, libraries, assets).
pub async fn ensure_vanilla(
    http: &reqwest::Client,
    paths: &McPaths,
    manifest: &Manifest,
    mc: &str,
    concurrency: usize,
    progress: Progress<'_>,
) -> Result<VersionJson, String> {
    let entry = manifest
        .versions
        .iter()
        .find(|v| v.id == mc)
        .cloned()
        .ok_or_else(|| format!("Minecraft version {mc} does not exist"))?;
    progress(&format!("Fetching {mc} metadata"));
    let version = ensure_version_json(http, paths, &entry).await?;

    if let Some(client) = version.downloads.as_ref().and_then(|d| d.client.clone()) {
        let jar = paths.version_dir(mc).join(format!("{mc}.jar"));
        progress(&format!("Downloading Minecraft {mc}"));
        download_to(http, &client.url, &jar, client.sha1.as_deref()).await?;
    }

    ensure_libraries(http, paths, &version.libraries, progress).await?;
    ensure_assets(http, paths, &version, concurrency, progress).await?;
    Ok(version)
}

/// Picks the newest fabric loader for a Minecraft version.
pub async fn latest_fabric_loader(http: &reqwest::Client, mc: &str) -> Result<String, String> {
    #[derive(Deserialize)]
    struct LoaderEntry {
        loader: LoaderVersion,
    }
    #[derive(Deserialize)]
    struct LoaderVersion {
        version: String,
        #[serde(default)]
        stable: bool,
    }
    let url = format!("https://meta.fabricmc.net/v2/versions/loader/{mc}");
    let list: Vec<LoaderEntry> = http
        .get(&url)
        .send()
        .await
        .map_err(|e| format!("fabric loader list failed: {e}"))?
        .error_for_status()
        .map_err(|e| format!("fabric loader list error: {e}"))?
        .json()
        .await
        .map_err(|e| format!("fabric loader list parse failed: {e}"))?;
    list.iter()
        .find(|entry| entry.loader.stable)
        .or_else(|| list.first())
        .map(|entry| entry.loader.version.clone())
        .ok_or_else(|| format!("no fabric loader available for {mc}"))
}

/// Installs a Fabric profile json next to the vanilla version and returns its version id.
pub async fn ensure_fabric(
    http: &reqwest::Client,
    paths: &McPaths,
    mc: &str,
    loader_version: Option<&str>,
    progress: Progress<'_>,
) -> Result<(String, String), String> {
    let loader = match loader_version {
        Some(v) if !v.is_empty() => v.to_string(),
        _ => latest_fabric_loader(http, mc).await?,
    };
    progress(&format!("Fetching Fabric {loader} for {mc}"));
    let url = format!("https://meta.fabricmc.net/v2/versions/loader/{mc}/{loader}/profile/json");
    let text = http
        .get(&url)
        .send()
        .await
        .map_err(|e| format!("fabric profile request failed: {e}"))?
        .error_for_status()
        .map_err(|e| format!("fabric profile error: {e}"))?
        .text()
        .await
        .map_err(|e| format!("fabric profile read failed: {e}"))?;
    let version: VersionJson = serde_json::from_str(&text)
        .map_err(|e| format!("fabric profile parse failed: {e}"))?;
    let id = if version.id.is_empty() {
        format!("fabric-loader-{loader}-{mc}")
    } else {
        version.id.clone()
    };
    let dir = paths.version_dir(&id);
    tokio::fs::create_dir_all(&dir)
        .await
        .map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    tokio::fs::write(paths.version_json_path(&id), &text)
        .await
        .map_err(|e| format!("cannot write fabric profile: {e}"))?;
    ensure_libraries(http, paths, &version.libraries, progress).await?;
    Ok((id, loader))
}

const NEOFORGE_MAVEN: &str =
    "https://maven.neoforged.net/releases/net/neoforged/neoforge";

async fn neoforge_versions(http: &reqwest::Client) -> Result<Vec<String>, String> {
    let xml = http
        .get(format!("{NEOFORGE_MAVEN}/maven-metadata.xml"))
        .send()
        .await
        .map_err(|e| format!("neoforge metadata failed: {e}"))?
        .error_for_status()
        .map_err(|e| format!("neoforge metadata error: {e}"))?
        .text()
        .await
        .map_err(|e| format!("neoforge metadata read failed: {e}"))?;
    let mut versions = Vec::new();
    let mut rest = xml.as_str();
    while let Some(start) = rest.find("<version>") {
        let after = &rest[start + 9..];
        if let Some(end) = after.find("</version>") {
            versions.push(after[..end].to_string());
            rest = &after[end + 10..];
        } else {
            break;
        }
    }
    Ok(versions)
}

/// Minecraft 1.21.1 -> [21, 1], 26.3 -> [26, 3]. NeoForge drops the leading 1
/// from the Minecraft version, so its builds for 1.21.1 start with 21.1.
fn neoforge_mc_parts(mc: &str) -> Vec<u64> {
    mc.strip_prefix("1.")
        .unwrap_or(mc)
        .split('.')
        .filter_map(|part| part.trim().parse::<u64>().ok())
        .collect()
}

/// True only for builds of that exact Minecraft line: 21.1.268 for 1.21.1,
/// 26.3.0.118 for 26.3, and never 21.10.x for 1.21 or 26.30.x for 26.3.
fn neoforge_line_matches(candidate: &str, mc_parts: &[u64]) -> bool {
    if mc_parts.is_empty() {
        return false;
    }
    let parts: Vec<u64> = candidate
        .split('.')
        .filter_map(|part| part.trim().parse::<u64>().ok())
        .collect();
    parts.len() > mc_parts.len() && parts[..mc_parts.len()] == *mc_parts
}

/// The newest finished build for a Minecraft line. Pre-releases are used only
/// when the line has nothing else (26.x started out as 26.3.0.N-beta).
fn pick_neoforge_from(versions: &[String], mc: &str) -> Option<String> {
    let parts = neoforge_mc_parts(mc);
    let matching: Vec<&String> = versions
        .iter()
        .filter(|candidate| neoforge_line_matches(candidate, &parts))
        .collect();
    let finished: Vec<&String> = matching
        .iter()
        .copied()
        .filter(|candidate| !candidate.contains('-') && !candidate.contains('+'))
        .collect();
    let candidates = if finished.is_empty() { matching } else { finished };
    candidates
        .into_iter()
        .max_by_key(|candidate| version_key(candidate.as_str()))
        .cloned()
}

/// Picks the newest NeoForge build for a Minecraft version: 1.21.1 -> 21.1.x,
/// 26.3 -> 26.3.0.x. The maven list mixes every Minecraft line, so the match
/// has to compare numbers; the old string-prefix guess built "21.1.1." for
/// 1.21.1 and never found a build.
pub async fn pick_neoforge_version(
    http: &reqwest::Client,
    mc: &str,
) -> Result<String, String> {
    let versions = neoforge_versions(http).await?;
    pick_neoforge_from(&versions, mc)
        .ok_or_else(|| format!("no NeoForge build found for Minecraft {mc}"))
}

fn version_key(v: &str) -> Vec<u64> {
    v.split(|c: char| !c.is_ascii_digit())
        .filter(|s| !s.is_empty())
        .filter_map(|s| s.parse::<u64>().ok())
        .collect()
}

/// Runs the official NeoForge installer so patched libraries match exactly what the
/// upstream tooling expects. Requires a Java binary.
pub async fn ensure_neoforge(
    http: &reqwest::Client,
    paths: &McPaths,
    mc: &str,
    neoforge_version: Option<&str>,
    java: &Path,
    progress: Progress<'_>,
) -> Result<(String, String), String> {
    let version = match neoforge_version {
        Some(v) if !v.is_empty() && v != "latest" => v.to_string(),
        _ => pick_neoforge_version(http, mc).await?,
    };
    progress(&format!("Fetching NeoForge {version}"));

    let installer_dir = paths.versions().join(".installers");
    let installer = installer_dir.join(format!("neoforge-{version}-installer.jar"));
    download_to(
        http,
        &format!("{NEOFORGE_MAVEN}/{version}/neoforge-{version}-installer.jar"),
        &installer,
        None,
    )
    .await?;

    let marker = paths.version_dir(&format!("neoforge-{version}")).join(".installed");
    if !marker.exists() {
        progress("Running NeoForge installer (this takes a minute)");
        tokio::fs::create_dir_all(paths.root.clone())
            .await
            .map_err(|e| format!("cannot create {}", paths.root.display()))?;
        // The official installer refuses to run without a launcher profile:
        // "There is no minecraft launcher profile in ...". Vanilla launchers
        // create this file, so a fresh launcher root has none.
        let profiles = paths.root.join("launcher_profiles.json");
        if !profiles.exists() {
            tokio::fs::write(&profiles, br#"{"profiles":{},"settings":{},"version":3}"#)
                .await
                .map_err(|e| format!("cannot write launcher_profiles.json: {e}"))?;
        }
        let output = tokio::process::Command::new(java)
            .arg("-jar")
            .arg(&installer)
            .arg("--installClient")
            .arg(&paths.root)
            .output()
            .await
            .map_err(|e| format!("cannot run NeoForge installer with {}: {e}", java.display()))?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            let stdout = String::from_utf8_lossy(&output.stdout);
            return Err(format!(
                "NeoForge installer failed: {}{}",
                stdout.chars().take(600).collect::<String>(),
                stderr.chars().take(600).collect::<String>()
            ));
        }
        let _ = tokio::fs::create_dir_all(paths.version_dir(&format!("neoforge-{version}"))).await;
        let _ = tokio::fs::write(&marker, b"ok").await;
    }

    // The installer names its version folder itself; find the json that matches.
    let mut found = None;
    if let Ok(mut entries) = tokio::fs::read_dir(paths.versions()).await {
        while let Ok(Some(entry)) = entries.next_entry().await {
            let name = entry.file_name().to_string_lossy().to_string();
            let json = entry.path().join(format!("{name}.json"));
            // Only the folder the installer just wrote for this version counts;
            // falling back to "any neoforge folder" could launch a stale one.
            if name.starts_with("neoforge") && name.contains(&version) && json.exists() {
                found = Some(name);
                break;
            }
        }
    }
    let id = found.ok_or_else(|| {
        format!("NeoForge installer finished but no version json for {version} was found")
    })?;
    let json = read_version_json(paths, &id)?;
    ensure_libraries(http, paths, &json.libraries, progress).await?;
    Ok((id, version))
}

pub fn parse_java_major(version_output: &str) -> Option<u32> {
    let start = version_output.find('"')?;
    let rest = &version_output[start + 1..];
    let end = rest.find('"')?;
    let version = &rest[..end];
    let mut parts = version.split('.');
    let first = parts.next()?;
    if first == "1" {
        parts.next()?.parse().ok()
    } else {
        first.parse().ok()
    }
}

pub fn java_major(path: &Path) -> Option<u32> {
    let output = std::process::Command::new(path)
        .arg("-version")
        .output()
        .ok()?;
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    parse_java_major(&text)
}

fn java_candidates(override_path: Option<&str>) -> Vec<PathBuf> {
    let mut list = Vec::new();
    if let Some(path) = override_path {
        if !path.is_empty() {
            list.push(PathBuf::from(path));
        }
    }
    if let Ok(home) = std::env::var("JAVA_HOME") {
        list.push(PathBuf::from(home).join("bin/java"));
    }
    if let Ok(paths) = std::env::var("PATH") {
        for dir in paths.split(':') {
            list.push(PathBuf::from(dir).join("java"));
        }
    }
    for base in ["/usr/lib/jvm", "/usr/java", "/opt/java", "/opt/jdk"] {
        if let Ok(entries) = std::fs::read_dir(base) {
            for entry in entries.flatten() {
                list.push(entry.path().join("bin/java"));
            }
        }
    }
    if let Some(home) = dirs::home_dir() {
        list.push(home.join(".sdkman/candidates/java/current/bin/java"));
        list.push(home.join(".local/share/mise/installs/java/latest/bin/java"));
    }
    list
}

/// Finds a Java binary new enough for the version, preferring exact-ish matches.
pub fn find_java(required: u32, override_path: Option<&str>) -> Result<PathBuf, String> {
    let mut seen = Vec::new();
    let mut best: Option<(u32, PathBuf)> = None;
    for candidate in java_candidates(override_path) {
        if seen.contains(&candidate) || !candidate.exists() {
            continue;
        }
        seen.push(candidate.clone());
        if let Some(major) = java_major(&candidate) {
            if major >= required {
                return Ok(candidate);
            }
            if best.as_ref().map(|(m, _)| major > *m).unwrap_or(true) {
                best = Some((major, candidate));
            }
        }
    }
    match best {
        Some((major, path)) => Err(format!(
            "Minecraft needs Java {required}, but the newest Java found is {major} ({}). Install Java {required} or set the Java path in Settings.",
            path.display()
        )),
        None => Err(format!(
            "No Java runtime found. Install Java {required} (Temurin recommended) or set the Java path in Settings."
        )),
    }
}

pub fn java_hint() -> Option<String> {
    for candidate in java_candidates(None) {
        if candidate.exists() {
            if let Some(major) = java_major(&candidate) {
                return Some(format!("Java {major} at {}", candidate.display()));
            }
        }
    }
    None
}

fn find_java_in(dir: &Path, required: u32) -> Option<PathBuf> {
    let mut stack = vec![(dir.to_path_buf(), 0usize)];
    let mut fallback: Option<PathBuf> = None;
    while let Some((current, depth)) = stack.pop() {
        if depth > 4 {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(&current) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push((path, depth + 1));
            } else if path.file_name().and_then(|n| n.to_str()) == Some("java") {
                if path.parent().and_then(|p| p.file_name()).and_then(|n| n.to_str()) == Some("bin") {
                    match java_major(&path) {
                        Some(major) if major >= required => return Some(path),
                        Some(_) => fallback = Some(path),
                        None => {}
                    }
                }
            }
        }
    }
    fallback
}

#[derive(Deserialize)]
struct AdoptiumAsset {
    #[serde(default)]
    binary: Option<AdoptiumBinary>,
}

#[derive(Deserialize)]
struct AdoptiumBinary {
    #[serde(default)]
    package: Option<AdoptiumPackage>,
}

#[derive(Deserialize)]
struct AdoptiumPackage {
    #[serde(default)]
    link: String,
    #[serde(default)]
    checksum: String,
}

/// Returns a Java binary new enough for the version, downloading a Temurin JRE into
/// <data>/runtimes when the system Java is too old (Minecraft 26.x needs Java 25).
pub async fn ensure_java(
    http: &reqwest::Client,
    data: &Path,
    required: u32,
    override_path: Option<&str>,
) -> Result<PathBuf, String> {
    // `find_java` honours a configured JVM only when it is new enough for the
    // version; a Java 21 path kept for 1.21.1 must never start 26.3. A rejected
    // override falls through to a matching runtime or the auto-download below.
    if let Ok(found) = find_java(required, override_path) {
        return Ok(found);
    }

    let runtime_dir = data.join("runtimes").join(format!("temurin-{required}"));
    if let Some(found) = find_java_in(&runtime_dir, required) {
        return Ok(found);
    }

    let arch = if cfg!(target_arch = "aarch64") { "aarch64" } else { "x64" };
    let api = format!(
        "https://api.adoptium.net/v3/assets/latest/{required}/hotspot?architecture={arch}&image_type=jre&os=linux&vendor=eclipse"
    );
    let assets: Vec<AdoptiumAsset> = http
        .get(&api)
        .send()
        .await
        .map_err(|e| format!("cannot reach the Java download service: {e}"))?
        .error_for_status()
        .map_err(|e| format!("Java download service error: {e}"))?
        .json()
        .await
        .map_err(|e| format!("Java download service returned junk: {e}"))?;
    let package = assets
        .into_iter()
        .find_map(|asset| asset.binary.and_then(|b| b.package))
        .ok_or_else(|| format!("no Temurin JRE {required} is available for this platform"))?;

    let archive = data.join("runtimes").join(format!("temurin-{required}.tar.gz"));
    if let Some(parent) = archive.parent() {
        tokio::fs::create_dir_all(parent).await.ok();
    }
    download_to(http, &package.link, &archive, None).await?;

    let bytes = tokio::fs::read(&archive)
        .await
        .map_err(|e| format!("cannot read downloaded Java: {e}"))?;
    if !package.checksum.is_empty() {
        let mut hasher = Sha256::new();
        hasher.update(&bytes);
        let actual = hex(&hasher.finalize());
        if actual != package.checksum {
            let _ = tokio::fs::remove_file(&archive).await;
            return Err("downloaded Java failed its checksum, try again".into());
        }
    }

    let destination = runtime_dir.clone();
    tokio::fs::create_dir_all(&destination).await.ok();
    let archive_clone = archive.clone();
    tauri::async_runtime::spawn_blocking(move || -> Result<(), String> {
        let file = std::fs::File::open(&archive_clone)
            .map_err(|e| format!("cannot open Java archive: {e}"))?;
        let decoder = GzDecoder::new(file);
        let mut tar = tar::Archive::new(decoder);
        tar.unpack(&destination)
            .map_err(|e| format!("cannot extract Java: {e}"))?;
        Ok(())
    })
    .await
    .map_err(|e| format!("Java extraction failed: {e}"))??;

    let _ = tokio::fs::remove_file(&archive).await;
    find_java_in(&runtime_dir, required)
        .ok_or_else(|| format!("Java was downloaded but no java binary was found in {}", runtime_dir.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neoforge_lines_are_matched_numerically() {
        assert_eq!(neoforge_mc_parts("1.21.1"), vec![21, 1]);
        assert_eq!(neoforge_mc_parts("26.3"), vec![26, 3]);
        assert!(neoforge_line_matches("21.1.268", &[21, 1]));
        assert!(neoforge_line_matches("26.3.0.118", &[26, 3]));
        assert!(!neoforge_line_matches("21.10.1", &[21, 1]));
        assert!(!neoforge_line_matches("26.30.0", &[26, 3]));
        assert!(!neoforge_line_matches("26.2.0.95", &[26, 3]));
        assert!(!neoforge_line_matches("26.3", &[26, 3]));
    }

    #[test]
    fn newest_build_for_the_line_wins() {
        let versions = vec![
            "21.1.266".to_string(),
            "21.1.268".to_string(),
            "21.10.1".to_string(),
            "26.1.2.130".to_string(),
            "26.3.0.118".to_string(),
            "26.3.0.9-beta".to_string(),
        ];
        assert_eq!(
            pick_neoforge_from(&versions, "1.21.1").as_deref(),
            Some("21.1.268")
        );
        assert_eq!(
            pick_neoforge_from(&versions, "26.3").as_deref(),
            Some("26.3.0.118")
        );
        assert_eq!(pick_neoforge_from(&versions, "1.20.1"), None);
    }

    #[test]
    fn a_line_with_only_prereleases_still_resolves() {
        let versions = vec!["26.4.0.3-beta".to_string(), "26.3.0.118".to_string()];
        assert_eq!(
            pick_neoforge_from(&versions, "26.4").as_deref(),
            Some("26.4.0.3-beta")
        );
    }

    #[test]
    fn java_version_output_is_parsed() {
        assert_eq!(
            parse_java_major("openjdk version \"21.0.13\" 2026-10-24"),
            Some(21)
        );
        assert_eq!(parse_java_major("openjdk version \"1.8.0_402\""), Some(8));
        assert_eq!(
            parse_java_major("openjdk version \"25.0.5.1\" 2026-10-21"),
            Some(25)
        );
    }

    /// Network test: proves the Temurin download/checksum/extract path used when
    /// system Java is too old (26.3 on a Java 21 machine). Ignored by default.
    #[test]
    #[ignore = "downloads a ~45 MB Temurin JRE; run with --ignored"]
    fn downloads_temurin_when_the_configured_java_is_too_old() {
        let dir = std::env::temp_dir().join("weave-launcher-java25-test");
        let _ = std::fs::remove_dir_all(&dir);
        let http = reqwest::Client::builder()
            .user_agent("WeaveLauncher/test")
            .timeout(std::time::Duration::from_secs(300))
            .build()
            .unwrap();
        let too_old = ["/usr/bin/java", "/usr/lib/jvm/default-java/bin/java"]
            .iter()
            .find(|path| Path::new(path).exists())
            .map(|path| path.to_string());
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let java = runtime
            .block_on(ensure_java(&http, &dir, 25, too_old.as_deref()))
            .expect("Java 25 should resolve or download");
        let major = java_major(&java).expect("the chosen java should run");
        assert!(
            major >= 25,
            "expected Java 25+, got {major} at {}",
            java.display()
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
