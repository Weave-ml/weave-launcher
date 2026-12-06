use crate::store::{Profile, ProfileMod};
use semver::Version;
use serde::Serialize;
use std::collections::HashMap;
use std::io::Read;
use std::path::Path;
use std::path::PathBuf;

/// The useful part of a mod jar's metadata. Forge-family jars declare this in
/// `META-INF/mods.toml`/`neoforge.mods.toml`, Fabric ones in `fabric.mod.json`.
#[derive(Clone, Debug, Default)]
pub struct JarMetadata {
    pub mod_id: String,
    pub name: String,
    pub version: String,
    /// fabric | neoforge | both | unknown
    pub loader: String,
    /// The Minecraft version range the jar declares, when it declares one.
    pub minecraft: Option<String>,
    pub dependencies: Vec<JarDependency>,
    /// Fabric half of a multi-loader jar, kept separately so a Fabric profile
    /// checks the metadata the loader will actually use.
    pub fabric_minecraft: Option<String>,
    pub fabric_dependencies: Vec<JarDependency>,
    /// Mod ids this jar also satisfies (Fabric `provides`, bundled jars).
    pub provides: Vec<String>,
    /// Mod ids this jar declares incompatible, with the incompatible range.
    pub breaks: Vec<JarDependency>,
    pub fabric_breaks: Vec<JarDependency>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct JarDependency {
    pub mod_id: String,
    pub range: Option<String>,
    pub mandatory: bool,
}

fn read_zip_text(path: &Path, names: &[&str]) -> Option<(String, String)> {
    let file = std::fs::File::open(path).ok()?;
    let mut zip = zip::ZipArchive::new(file).ok()?;
    for name in names {
        let Ok(mut entry) = zip.by_name(name) else {
            continue;
        };
        if entry.size() > 2 * 1024 * 1024 {
            continue;
        }
        let mut text = String::new();
        if entry.read_to_string(&mut text).is_ok() {
            return Some(((*name).to_string(), text));
        }
    }
    None
}

fn manifest_version(path: &Path) -> Option<String> {
    let (_, text) = read_zip_text(path, &["META-INF/MANIFEST.MF"])?;
    for line in text.lines() {
        if let Some(value) = line
            .strip_prefix("Implementation-Version:")
            .or_else(|| line.strip_prefix("Specification-Version:"))
        {
            let value = value.trim();
            if !value.is_empty() {
                return Some(value.to_string());
            }
        }
    }
    None
}

fn dep_ranges(value: &serde_json::Value) -> Vec<JarDependency> {
    let mut out = Vec::new();
    let Some(map) = value.as_object() else {
        return out;
    };
    for (id, range) in map {
        if id == "minecraft" {
            continue;
        }
        let range = match range {
            serde_json::Value::String(value) => Some(value.clone()),
            serde_json::Value::Array(values) => Some(
                values
                    .iter()
                    .filter_map(|value| value.as_str())
                    .collect::<Vec<_>>()
                    .join(" || "),
            ),
            _ => None,
        };
        out.push(JarDependency {
            mod_id: id.clone(),
            range,
            mandatory: true,
        });
    }
    out
}

fn read_fabric(path: &Path, version: &str) -> Option<JarMetadata> {
    let (_, text) = read_zip_text(path, &["fabric.mod.json"])?;
    let json: serde_json::Value = serde_json::from_str(&text).ok()?;
    let mod_id = json
        .get("id")
        .and_then(|value| value.as_str())
        .unwrap_or_default()
        .to_string();
    if mod_id.is_empty() {
        return None;
    }
    let name = json
        .get("name")
        .and_then(|value| value.as_str())
        .unwrap_or(&mod_id)
        .to_string();
    let declared_version = json
        .get("version")
        .and_then(|value| value.as_str())
        .filter(|value| !value.starts_with("${"))
        .unwrap_or(version)
        .to_string();
    let minecraft = json
        .get("depends")
        .and_then(|value| value.get("minecraft"))
        .and_then(|value| value.as_str())
        .map(|value| value.to_string());
    let mut dependencies = json
        .get("depends")
        .map(dep_ranges)
        .unwrap_or_default();
    // Fabric API's many modules live inside one jar, so a missing `fabric-api`
    // is a real problem but `fabric-api-base` etc. are not separate installs.
    dependencies.retain(|dep| {
        !matches!(dep.mod_id.as_str(), "fabricloader" | "fabric" | "java")
    });
    let mut provides = json
        .get("provides")
        .and_then(|value| value.as_array())
        .map(|values| {
            values
                .iter()
                .filter_map(|value| value.as_str().map(str::to_string))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    // Fabric's `jars` entry declares mods bundled inside this jar.
    if let Some(jars) = json.get("jars").and_then(|value| value.as_array()) {
        for jar in jars {
            if let Some(id) = jar.get("id").and_then(|value| value.as_str()) {
                provides.push(id.to_string());
            }
        }
    }
    let breaks = json
        .get("breaks")
        .map(dep_ranges)
        .unwrap_or_default();
    Some(JarMetadata {
        mod_id,
        name,
        version: declared_version,
        loader: "fabric".into(),
        minecraft: minecraft.clone(),
        dependencies: dependencies.clone(),
        fabric_minecraft: minecraft,
        fabric_dependencies: dependencies,
        provides,
        breaks: breaks.clone(),
        fabric_breaks: breaks,
    })
}

fn toml_string(table: &toml::Value, key: &str) -> Option<String> {
    table
        .get(key)
        .and_then(|value| value.as_str())
        .map(|value| value.to_string())
}

fn read_forge(path: &Path, version: &str) -> Option<JarMetadata> {
    let (_, text) = read_zip_text(
        path,
        &["META-INF/neoforge.mods.toml", "META-INF/mods.toml"],
    )?;
    let root: toml::Value = toml::from_str(&text).ok()?;
    let mods = root.get("mods")?.as_array()?;
    let first = mods.first()?;
    let mod_id = toml_string(first, "modId")?;
    let name = toml_string(first, "displayName").unwrap_or_else(|| mod_id.clone());
    let mut declared = toml_string(first, "version").unwrap_or_else(|| version.to_string());
    if declared.contains("${file.jarVersion}") {
        declared = declared.replace("${file.jarVersion}", version);
    }
    let mut minecraft = None;
    let mut dependencies = Vec::new();
    let mut breaks = Vec::new();
    if let Some(deps) = root.get("dependencies").and_then(|value| value.as_table()) {
        for list in deps.values() {
            let Some(entries) = list.as_array() else {
                continue;
            };
            for entry in entries {
                let Some(dep_id) = toml_string(entry, "modId") else {
                    continue;
                };
                let range = toml_string(entry, "versionRange");
                let kind = toml_string(entry, "type").unwrap_or_else(|| "required".into());
                let mandatory = entry
                    .get("mandatory")
                    .and_then(|value| value.as_bool())
                    .unwrap_or(true);
                if dep_id == "minecraft" {
                    minecraft = range;
                    continue;
                }
                if matches!(dep_id.as_str(), "neoforge" | "forge" | "fabricloader" | "java") {
                    continue;
                }
                if kind == "incompatible" {
                    breaks.push(JarDependency {
                        mod_id: dep_id,
                        range,
                        mandatory: false,
                    });
                } else if mandatory && kind != "optional" && kind != "discouraged" {
                    dependencies.push(JarDependency {
                        mod_id: dep_id,
                        range,
                        mandatory: true,
                    });
                }
            }
        }
    }
    Some(JarMetadata {
        mod_id,
        name,
        version: declared,
        loader: "neoforge".into(),
        minecraft,
        dependencies,
        fabric_minecraft: None,
        fabric_dependencies: Vec::new(),
        provides: Vec::new(),
        breaks,
        fabric_breaks: Vec::new(),
    })
}

pub fn read_jar(path: &Path) -> Result<JarMetadata, String> {
    use std::sync::{Mutex, OnceLock};
    type Cache = HashMap<(PathBuf, u64, u64), Result<JarMetadata, String>>;
    static CACHE: OnceLock<Mutex<Cache>> = OnceLock::new();
    let metadata = std::fs::metadata(path).ok();
    let modified = metadata
        .as_ref()
        .and_then(|meta| meta.modified().ok())
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|duration| duration.as_nanos() as u64)
        .unwrap_or(0);
    let size = metadata.map(|meta| meta.len()).unwrap_or(0);
    let key = (path.to_path_buf(), modified, size);
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(cache) = cache.lock() {
        if let Some(result) = cache.get(&key) {
            return result.clone();
        }
    }
    let result = read_jar_depth(path, 0);
    if let Ok(mut cache) = cache.lock() {
        if cache.len() > 1024 {
            cache.clear();
        }
        cache.insert(key, result.clone());
    }
    result
}

/// Some mods (Kotlin for Forge, MezzConfig, Essential) ship as a small loader
/// wrapper with the real mod nested inside. Try those jars before declaring the
/// outer file unreadable, otherwise preflight reports bundled dependencies as
/// missing.
fn read_jar_entry(
    zip: &mut zip::ZipArchive<std::fs::File>,
    name: &str,
    depth: usize,
) -> Option<JarMetadata> {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let Ok(mut entry) = zip.by_name(name) else {
        return None;
    };
    if entry.size() >= 128 * 1024 * 1024 {
        return None;
    }
    let temp = std::env::temp_dir().join(format!(
        "weave-modmeta-{}-{}.jar",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let Ok(mut out) = std::fs::File::create(&temp) else {
        return None;
    };
    if std::io::copy(&mut entry, &mut out).is_err() {
        let _ = std::fs::remove_file(&temp);
        return None;
    }
    drop(out);
    let result = read_jar_depth(&temp, depth + 1).ok();
    let _ = std::fs::remove_file(&temp);
    result
}

fn read_nested_jar(path: &Path, depth: usize) -> Option<JarMetadata> {
    if depth >= 2 {
        return None;
    }
    let file = std::fs::File::open(path).ok()?;
    let mut zip = zip::ZipArchive::new(file).ok()?;
    let mut names = Vec::new();
    for index in 0..zip.len() {
        let Ok(entry) = zip.by_index(index) else {
            continue;
        };
        let name = entry.name().to_string();
        if name.ends_with(".jar") && entry.size() < 128 * 1024 * 1024 {
            names.push(name);
        }
    }
    for name in names {
        if let Some(meta) = read_jar_entry(&mut zip, &name, depth) {
            return Some(meta);
        }
    }
    None
}

/// JarJar-bundled jars satisfy their dependency ids without a separate install.
/// The metadata only gives the nested file path, so read that jar's mod id.
fn bundled_provides(path: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let Ok(file) = std::fs::File::open(path) else {
        return out;
    };
    let Ok(mut zip) = zip::ZipArchive::new(file) else {
        return out;
    };
    let mut text = String::new();
    {
        let Ok(mut entry) = zip.by_name("META-INF/jarjar/metadata.json") else {
            return out;
        };
        if entry.size() > 1024 * 1024 || entry.read_to_string(&mut text).is_err() {
            return out;
        }
    }
    let Ok(json) = serde_json::from_str::<serde_json::Value>(&text) else {
        return out;
    };
    let Some(jars) = json.get("jars").and_then(|value| value.as_array()) else {
        return out;
    };
    for jar in jars {
        let Some(nested) = jar.get("path").and_then(|value| value.as_str()) else {
            continue;
        };
        if let Some(meta) = read_jar_entry(&mut zip, nested, 1) {
            out.push(meta.mod_id);
            out.extend(meta.provides);
        }
    }
    out
}

fn read_jar_depth(path: &Path, depth: usize) -> Result<JarMetadata, String> {
    let version = manifest_version(path).unwrap_or_default();
    let fabric = read_fabric(path, &version);
    let forge = read_forge(path, &version);
    let mut meta = match (fabric, forge) {
        (Some(mut fabric), Some(mut forge)) => {
            // A multi-loader jar is governed by its NeoForge metadata on a
            // NeoForge profile. Using its Fabric dependencies there would ask
            // for Fabric API and modules that do not exist in a NeoForge mods
            // folder, so keep only the loader-neutral identity/provides.
            fabric.loader = "both".into();
            fabric.dependencies = std::mem::take(&mut forge.dependencies);
            fabric.breaks.extend(forge.breaks);
            fabric.minecraft = forge.minecraft.or(fabric.minecraft);
            fabric
        }
        (Some(fabric), None) => fabric,
        (None, Some(forge)) => forge,
        (None, None) => {
            return read_nested_jar(path, depth)
                .ok_or_else(|| "no mod metadata (fabric.mod.json or mods.toml)".into())
        }
    };
    for id in bundled_provides(path) {
        if !meta.provides.iter().any(|existing| existing == &id) {
            meta.provides.push(id);
        }
    }
    meta.breaks.sort_by(|a, b| a.mod_id.cmp(&b.mod_id));
    meta.breaks.dedup_by(|a, b| a.mod_id == b.mod_id && a.range == b.range);
    Ok(meta)
}

fn normalize_version(value: &str) -> Option<Version> {
    let mut parts: Vec<&str> = value.trim().split('.').collect();
    if parts.is_empty() || parts.iter().any(|part| part.is_empty()) {
        return None;
    }
    while parts.len() < 3 {
        parts.push("0");
    }
    Version::parse(&parts[..3].join(".")).ok()
}

/// Returns `None` when the range uses syntax we do not understand, so preflight
/// never blocks a launch on a guess.
pub fn range_allows(version: &str, range: &str) -> Option<bool> {
    let range = range.trim();
    if range.is_empty() || range == "*" {
        return Some(true);
    }
    let version = normalize_version(version)?;
    let alternatives: Vec<&str> = range.split("||").collect();
    let mut unknown = false;
    for alternative in alternatives {
        let alternative = alternative.trim();
        if alternative.is_empty() {
            continue;
        }
        if let Some(result) = maven_allows(&version, alternative) {
            if result {
                return Some(true);
            }
            continue;
        }
        if let Some(result) = caret_allows(&version, alternative) {
            if result {
                return Some(true);
            }
            continue;
        }
        unknown = true;
    }
    if unknown {
        None
    } else {
        Some(false)
    }
}

/// Minecraft version ranges in NeoForge jars often use an exclusive upper bound
/// equal to the patch they target (`[1.21,1.21.1)`), even though the jar is built
/// for 1.21.1. Treat that one boundary as inclusive; dependency ranges keep the
/// strict Maven meaning.
fn minecraft_range_allows(version: &str, range: &str) -> Option<bool> {
    let result = range_allows(version, range);
    if result != Some(false) {
        return result;
    }
    let range = range.trim();
    if !range.starts_with('[') || !range.ends_with(')') {
        return result;
    }
    let inner = range.trim_start_matches('[').trim_end_matches(')');
    let Some((_, high)) = inner.split_once(',') else {
        return result;
    };
    let high = high.trim();
    if normalize_version(high) == normalize_version(version) {
        Some(true)
    } else {
        result
    }
}

fn maven_allows(version: &Version, range: &str) -> Option<bool> {
    if range.starts_with('[') || range.starts_with('(') {
        let inclusive_low = range.starts_with('[');
        let inclusive_high = range.ends_with(']');
        let inner = range.trim_start_matches(['[', '(']).trim_end_matches([']', ')']);
        let (low, high) = inner.split_once(',')?;
        let low = low.trim();
        let high = high.trim();
        if !low.is_empty() {
            let low = normalize_version(low)?;
            if version < &low || (!inclusive_low && version == &low) {
                return Some(false);
            }
        }
        if !high.is_empty() {
            let high = normalize_version(high)?;
            if version > &high || (!inclusive_high && version == &high) {
                return Some(false);
            }
        }
        return Some(true);
    }
    None
}

fn caret_allows(version: &Version, range: &str) -> Option<bool> {
    // Fabric often uses `>=1.21 <1.22`, while other jars use `~1.21.1` or
    // `1.21.x`. Split the former into individual comparisons.
    let mut saw_operator = false;
    for piece in range.split_whitespace() {
        let piece = piece.trim_start_matches('^');
        if piece.is_empty() {
            continue;
        }
        if let Some(rest) = piece.strip_prefix(">=") {
            saw_operator = true;
            if version < &normalize_version(rest)? {
                return Some(false);
            }
        } else if let Some(rest) = piece.strip_prefix("<=") {
            saw_operator = true;
            if version > &normalize_version(rest)? {
                return Some(false);
            }
        } else if let Some(rest) = piece.strip_prefix('>') {
            saw_operator = true;
            if version <= &normalize_version(rest)? {
                return Some(false);
            }
        } else if let Some(rest) = piece.strip_prefix('<') {
            saw_operator = true;
            if version >= &normalize_version(rest)? {
                return Some(false);
            }
        } else if let Some(rest) = piece.strip_prefix('=') {
            saw_operator = true;
            if version != &normalize_version(rest)? {
                return Some(false);
            }
        } else if piece.contains('x') || piece.contains('X') || piece.contains('*') {
            let prefix = piece
                .trim_start_matches('~')
                .split(['.', '-'])
                .take_while(|part| *part != "x" && *part != "X" && *part != "*")
                .map(|part| part.trim_end_matches('x'))
                .collect::<Vec<_>>()
                .join(".");
            let prefix = normalize_version(&prefix)?;
            saw_operator = true;
            if version.major != prefix.major
                || (piece.split('.').count() > 1 && version.minor != prefix.minor)
            {
                return Some(false);
            }
        } else if piece.starts_with('~') {
            saw_operator = true;
            let base = normalize_version(piece.trim_start_matches('~'))?;
            if version.major != base.major || version.minor != base.minor {
                return Some(false);
            }
        } else if let Some(base) = normalize_version(piece) {
            // A bare version is commonly a minimum/recommended value, not an
            // exact pin. Treat it as compatible when the major.minor matches.
            saw_operator = true;
            if version.major != base.major || version.minor != base.minor {
                return Some(false);
            }
        } else {
            return None;
        }
    }
    saw_operator.then_some(true)
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct PreflightIssue {
    pub id: String,
    pub severity: String,
    pub title: String,
    pub detail: String,
    pub mod_id: Option<String>,
    pub mod_name: Option<String>,
    pub fix: Option<PreflightFix>,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct PreflightFix {
    pub kind: String,
    pub value: String,
    pub label: String,
}

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct PreflightReport {
    pub issues: Vec<PreflightIssue>,
    pub errors: usize,
    pub warnings: usize,
    pub summary: String,
}

struct InstalledJar<'a> {
    entry: &'a ProfileMod,
    meta: JarMetadata,
}

fn normalized_id(value: &str) -> String {
    value
        .to_lowercase()
        .replace(['-', ' '], "_")
        .trim_matches('_')
        .to_string()
}

fn issue_id(kind: &str, value: &str) -> String {
    format!("{kind}:{}", normalized_id(value))
}

pub fn preflight(profile: &Profile, mods_dir: &Path) -> PreflightReport {
    let mut issues = Vec::new();
    let mut jars: Vec<InstalledJar> = Vec::new();
    let mut unreadable = Vec::new();

    for entry in profile.mods.iter().filter(|entry| entry.enabled) {
        let Some(file) = entry.file_name.as_deref().filter(|file| !file.is_empty()) else {
            continue;
        };
        let path = mods_dir.join(file);
        if !path.exists() {
            let disabled = mods_dir.join(format!("{file}.disabled"));
            if disabled.exists() {
                continue;
            }
            issues.push(PreflightIssue {
                id: issue_id("missing_jar", &entry.id),
                severity: "warning".into(),
                title: format!("{} has no jar on disk", entry.name),
                detail: "Its metadata says it is enabled, but the file was moved or deleted."
                    .into(),
                mod_id: entry.slug.clone(),
                mod_name: Some(entry.name.clone()),
                fix: Some(PreflightFix {
                    kind: "redownload".into(),
                    value: entry.id.clone(),
                    label: "Download it again".into(),
                }),
            });
            continue;
        }
        match read_jar(&path) {
            Ok(meta) => jars.push(InstalledJar { entry, meta }),
            Err(error) => unreadable.push((entry, error)),
        }
    }

    for (entry, error) in unreadable {
        issues.push(PreflightIssue {
            id: issue_id("unreadable", &entry.id),
            severity: "warning".into(),
            title: format!("{} could not be inspected", entry.name),
            detail: error,
            mod_id: entry.slug.clone(),
            mod_name: Some(entry.name.clone()),
            fix: Some(PreflightFix {
                kind: "disable".into(),
                value: entry.id.clone(),
                label: "Disable it".into(),
            }),
        });
    }

    let mut by_mod_id: HashMap<String, Vec<usize>> = HashMap::new();
    for (index, jar) in jars.iter().enumerate() {
        by_mod_id
            .entry(normalized_id(&jar.meta.mod_id))
            .or_default()
            .push(index);
    }
    // Aliases (Fabric API modules, bundled jars) satisfy dependencies without
    // being a separate install, so they are not duplicate mod ids.
    let mut by_alias = by_mod_id.clone();
    for (index, jar) in jars.iter().enumerate() {
        for alias in &jar.meta.provides {
            by_alias
                .entry(normalized_id(alias))
                .or_default()
                .push(index);
        }
    }

    for (mod_id, indexes) in by_mod_id.iter().filter(|(_, indexes)| indexes.len() > 1) {
        let names = indexes
            .iter()
            .map(|index| jars[*index].entry.name.clone())
            .collect::<Vec<_>>()
            .join(", ");
        for (position, index) in indexes.iter().enumerate().skip(1) {
            let entry = jars[*index].entry;
            issues.push(PreflightIssue {
                id: format!("duplicate:{mod_id}:{}", entry.id),
                severity: "error".into(),
                title: format!("{} is installed more than once", entry.name),
                detail: format!(
                    "{} jars declare the mod id `{}`: {}. The loader cannot load duplicates.",
                    indexes.len(),
                    mod_id,
                    names
                ),
                mod_id: Some(mod_id.clone()),
                mod_name: Some(entry.name.clone()),
                fix: Some(PreflightFix {
                    kind: "remove".into(),
                    value: entry.id.clone(),
                    label: "Remove the duplicate".into(),
                }),
            });
            let _ = position;
        }
    }

    for jar in &jars {
        let entry = jar.entry;
        let fabric_profile = profile.loader == "fabric";
        let minecraft = if fabric_profile {
            jar.meta.fabric_minecraft.as_deref()
        } else {
            jar.meta.minecraft.as_deref()
        };
        let dependencies = if fabric_profile && !jar.meta.fabric_dependencies.is_empty() {
            &jar.meta.fabric_dependencies
        } else {
            &jar.meta.dependencies
        };
        let breaks = if fabric_profile && !jar.meta.fabric_breaks.is_empty() {
            &jar.meta.fabric_breaks
        } else {
            &jar.meta.breaks
        };
        if profile.loader == "neoforge" && jar.meta.loader == "fabric" {
            issues.push(PreflightIssue {
                id: issue_id("loader", &entry.id),
                severity: "error".into(),
                title: format!("{} is a Fabric mod", entry.name),
                detail: format!(
                    "{} declares Fabric metadata but this is a NeoForge profile. Install a NeoForge build instead.",
                    entry.name
                ),
                mod_id: Some(jar.meta.mod_id.clone()),
                mod_name: Some(entry.name.clone()),
                fix: Some(PreflightFix {
                    kind: "disable".into(),
                    value: entry.id.clone(),
                    label: "Disable it".into(),
                }),
            });
        } else if profile.loader == "fabric" && jar.meta.loader == "neoforge" {
            issues.push(PreflightIssue {
                id: issue_id("loader", &entry.id),
                severity: "error".into(),
                title: format!("{} is a NeoForge mod", entry.name),
                detail: format!(
                    "{} declares NeoForge metadata but this is a Fabric profile. Install a Fabric build instead.",
                    entry.name
                ),
                mod_id: Some(jar.meta.mod_id.clone()),
                mod_name: Some(entry.name.clone()),
                fix: Some(PreflightFix {
                    kind: "disable".into(),
                    value: entry.id.clone(),
                    label: "Disable it".into(),
                }),
            });
        }

        if let Some(range) = minecraft {
            if minecraft_range_allows(&profile.minecraft, range) == Some(false) {
                issues.push(PreflightIssue {
                    id: issue_id("minecraft", &entry.id),
                    severity: "error".into(),
                    title: format!("{} is for a different Minecraft version", entry.name),
                    detail: format!(
                        "{} needs Minecraft {}, but this profile is {}.",
                        entry.name, range, profile.minecraft
                    ),
                    mod_id: Some(jar.meta.mod_id.clone()),
                    mod_name: Some(entry.name.clone()),
                    fix: Some(PreflightFix {
                        kind: "disable".into(),
                        value: entry.id.clone(),
                        label: "Disable it".into(),
                    }),
                });
            }
        }

        for dep in dependencies {
            if !dep.mandatory {
                continue;
            }
            let key = normalized_id(&dep.mod_id);
            let present = by_alias.get(&key).and_then(|indexes| indexes.first());
            if present.is_none() {
                let slug_match = profile.mods.iter().any(|candidate| {
                    candidate.enabled
                        && (normalized_id(candidate.slug.as_deref().unwrap_or("")) == key
                            || normalized_id(&candidate.name) == key)
                });
                if slug_match {
                    continue;
                }
                let id = issue_id("dependency", &dep.mod_id);
                if issues.iter().any(|issue| issue.id == id) {
                    continue;
                }
                issues.push(PreflightIssue {
                    id,
                    // Missing dependencies are warnings: many mods bundle them
                    // with JarJar, and a false positive must never stop a launch.
                    severity: "warning".into(),
                    title: format!("{} is missing", dep.mod_id),
                    detail: format!(
                        "{} requires `{}`{}, but no installed jar provides it.",
                        entry.name,
                        dep.mod_id,
                        dep.range
                            .as_deref()
                            .map(|range| format!(" ({range})"))
                            .unwrap_or_default()
                    ),
                    mod_id: Some(dep.mod_id.clone()),
                    mod_name: None,
                    fix: Some(PreflightFix {
                        kind: "install".into(),
                        value: dep.mod_id.clone(),
                        label: format!("Install {}", dep.mod_id),
                    }),
                });
            } else if let (Some(range), Some(index)) = (dep.range.as_deref(), present) {
                if range_allows(&jars[*index].meta.version, range) == Some(false) {
                    let installed = &jars[*index];
                    issues.push(PreflightIssue {
                        id: issue_id("dependency_version", &dep.mod_id),
                        severity: "warning".into(),
                        title: format!("{} is too old for {}", installed.entry.name, entry.name),
                        detail: format!(
                            "{} requires {} {}, but {} {} is installed.",
                            entry.name,
                            dep.mod_id,
                            range,
                            installed.entry.name,
                            installed.meta.version
                        ),
                        mod_id: Some(dep.mod_id.clone()),
                        mod_name: Some(installed.entry.name.clone()),
                        fix: Some(PreflightFix {
                            kind: "update".into(),
                            value: installed.entry.id.clone(),
                            label: format!("Update {}", installed.entry.name),
                        }),
                    });
                }
            }
        }

        for broken in breaks {
            let key = normalized_id(&broken.mod_id);
            if let Some(index) = by_mod_id.get(&key).and_then(|indexes| indexes.first()) {
                let other = &jars[*index];
                // `incompatible` declarations can carry a range, e.g. More
                // Culling breaks Sodium only below 0.8.0. Respect it instead of
                // flagging every co-installation.
                if let Some(range) = broken.range.as_deref() {
                    if range_allows(&other.meta.version, range) == Some(false) {
                        continue;
                    }
                }
                issues.push(PreflightIssue {
                    id: issue_id("conflict", &format!("{}-{}", entry.id, broken.mod_id)),
                    severity: "error".into(),
                    title: format!("{} conflicts with {}", entry.name, other.entry.name),
                    detail: format!(
                        "{} declares `{}` incompatible with this profile.",
                        entry.name, broken.mod_id
                    ),
                    mod_id: Some(broken.mod_id.clone()),
                    mod_name: Some(other.entry.name.clone()),
                    fix: Some(PreflightFix {
                        kind: "disable".into(),
                        value: entry.id.clone(),
                        label: format!("Disable {}", entry.name),
                    }),
                });
            }
        }
    }

    // Keep the most actionable ordering deterministic: errors first, then by
    // title. The dialog shows the first one plus "and N more".
    issues.sort_by(|a, b| {
        b.severity
            .cmp(&a.severity)
            .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
    });
    let errors = issues.iter().filter(|issue| issue.severity == "error").count();
    let warnings = issues.len().saturating_sub(errors);
    let summary = match issues.first() {
        None => "No compatibility problems found".into(),
        Some(first) if issues.len() == 1 => first.title.clone(),
        Some(first) => format!("{} and {} more", first.title, issues.len() - 1),
    };
    PreflightReport {
        issues,
        errors,
        warnings,
        summary,
    }
}

/// A safe, short description used in the launch error before the full report is
/// opened. Kept separate so the launch command can fail without returning HTML.
pub fn blocking_summary(report: &PreflightReport) -> Option<String> {
    (report.errors > 0).then(|| {
        format!(
            "{} compatibility problem{} found. {}",
            report.errors,
            if report.errors == 1 { "" } else { "s" },
            report.summary
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maven_and_fabric_ranges_are_understood() {
        assert_eq!(range_allows("1.21.1", "[1.21.1,1.22)"), Some(true));
        assert_eq!(range_allows("1.22", "[1.21.1,1.22)"), Some(false));
        assert_eq!(range_allows("1.21.1", ">=1.21 <1.22"), Some(true));
        assert_eq!(range_allows("1.22", ">=1.21 <1.22"), Some(false));
        assert_eq!(range_allows("1.21.1", "1.21.x"), Some(true));
        assert_eq!(range_allows("1.20.1", "1.21.x"), Some(false));
        assert_eq!(range_allows("1.21.1", "totally-bogus"), None);
        // NeoForge jars commonly declare the target patch as an exclusive upper
        // bound; that must not look like a Minecraft version mismatch.
        assert_eq!(minecraft_range_allows("1.21.1", "[1.21,1.21.1)"), Some(true));
        assert_eq!(minecraft_range_allows("1.21.2", "[1.21,1.21.1)"), Some(false));
        assert_eq!(range_allows("0.8.14-beta.2", "[, 0.8.0)"), Some(false));
    }

    #[test]
    fn a_report_keeps_the_first_problem_and_counts_the_rest() {
        let report = PreflightReport {
            issues: vec![
                PreflightIssue {
                    id: "a".into(),
                    severity: "error".into(),
                    title: "Sodium is missing".into(),
                    detail: String::new(),
                    mod_id: None,
                    mod_name: None,
                    fix: None,
                },
                PreflightIssue {
                    id: "b".into(),
                    severity: "warning".into(),
                    title: "Something else".into(),
                    detail: String::new(),
                    mod_id: None,
                    mod_name: None,
                    fix: None,
                },
            ],
            errors: 1,
            warnings: 1,
            summary: "Sodium is missing and 1 more".into(),
        };
        assert!(blocking_summary(&report).unwrap().contains("1 compatibility problem"));
    }

    #[test]
    fn a_multi_loader_jar_uses_its_fabric_metadata_on_a_fabric_profile() {
        use std::io::Write;

        let dir = std::env::temp_dir().join(format!(
            "weave-preflight-test-{}",
            uuid::Uuid::new_v4().simple()
        ));
        let mods_dir = dir.join("mods");
        std::fs::create_dir_all(&mods_dir).unwrap();
        let jar_path = mods_dir.join("worldedit.jar");
        {
            let file = std::fs::File::create(&jar_path).unwrap();
            let mut zip = zip::ZipWriter::new(file);
            let options = zip::write::SimpleFileOptions::default();
            zip.start_file("fabric.mod.json", options).unwrap();
            zip.write_all(
                br#"{"id":"worldedit","name":"WorldEdit","version":"7.3.0","depends":{"fabric-api":">=0.90.0"}}"#,
            )
            .unwrap();
            zip.start_file("META-INF/neoforge.mods.toml", options)
                .unwrap();
            zip.write_all(
                br#"modLoader="javafml"
loaderVersion="[1,)"
license="MIT"
[[mods]]
modId="worldedit"
version="7.3.0"
displayName="WorldEdit"
[[dependencies.worldedit]]
modId="neoforge"
type="required"
versionRange="[21.1,)"
"#,
            )
            .unwrap();
            zip.finish().unwrap();
        }
        let profile = Profile {
            loader: "fabric".into(),
            minecraft: "1.21.1".into(),
            mods: vec![ProfileMod {
                id: "worldedit-id".into(),
                name: "WorldEdit".into(),
                source: "local".into(),
                file_name: Some("worldedit.jar".into()),
                ..Default::default()
            }],
            ..Default::default()
        };
        let report = preflight(&profile, &mods_dir);
        assert!(
            report
                .issues
                .iter()
                .any(|issue| issue.mod_id.as_deref() == Some("fabric-api")),
            "Fabric dependency was not reported: {:?}",
            report.issues
        );
        assert!(!report
            .issues
            .iter()
            .any(|issue| issue.mod_id.as_deref() == Some("neoforge")));
        let _ = std::fs::remove_dir_all(&dir);
    }

}
