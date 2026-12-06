use crate::store::{new_id, now, Profile, ProfileMod, Preset};
use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

fn safe_join(base: &Path, name: &str) -> Option<PathBuf> {
    let parts = name.split('/').filter(|p| !p.is_empty() && *p != ".").collect::<Vec<_>>();
    if parts.iter().any(|p| *p == "..") {
        return None;
    }
    let mut path = base.to_path_buf();
    for part in parts {
        path.push(part);
    }
    Some(path)
}

fn extract_zip_entry<R: Read>(reader: &mut R, dest: &Path) -> Result<u64, String> {
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
    }
    let mut out = std::fs::File::create(dest).map_err(|e| format!("cannot write {}: {e}", dest.display()))?;
    std::io::copy(reader, &mut out).map_err(|e| format!("cannot extract {}: {e}", dest.display()))
}

/// Extracts every `overrides/` (or `client-overrides/`) file into the instance dir.
fn extract_overrides(archive: &mut zip::ZipArchive<std::fs::File>, instance: &Path) -> Result<usize, String> {
    let mut count = 0;
    for index in 0..archive.len() {
        let mut entry = archive
            .by_index(index)
            .map_err(|e| format!("bad archive entry: {e}"))?;
        let name = entry.name().to_string();
        let relative = name
            .strip_prefix("overrides/")
            .or_else(|| name.strip_prefix("client-overrides/"));
        let Some(relative) = relative else { continue };
        if relative.is_empty() || entry.is_dir() {
            continue;
        }
        // NoRisk sometimes stores jars under overrides/mods/<version>/. Forge
        // and Fabric only scan the top-level mods folder, so flatten those
        // jars instead of extracting a directory the game will never read.
        let mut target = relative.to_string();
        if let Some(rest) = relative.strip_prefix("mods/") {
            if rest.contains('/') && rest.to_ascii_lowercase().ends_with(".jar") {
                if let Some(file) = rest.rsplit('/').next() {
                    target = format!("mods/{file}");
                }
            }
        }
        if let Some(dest) = safe_join(instance, &target) {
            extract_zip_entry(&mut entry, &dest)?;
            count += 1;
        }
    }
    Ok(count)
}

fn read_zip_json(archive: &mut zip::ZipArchive<std::fs::File>, name: &str) -> Option<String> {
    let mut entry = archive.by_name(name).ok()?;
    let mut text = String::new();
    entry.read_to_string(&mut text).ok()?;
    Some(text)
}

fn zip_entry_names(archive: &mut zip::ZipArchive<std::fs::File>) -> Vec<String> {
    (0..archive.len())
        .filter_map(|i| archive.by_index_raw(i).ok().map(|e| e.name().to_string()))
        .collect()
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct ImportedPack {
    pub name: String,
    pub loader: String,
    pub loader_version: Option<String>,
    pub minecraft: String,
    pub mods: Vec<ProfileMod>,
    pub overrides: usize,
    pub format: String,
    pub notes: Vec<String>,
}

#[derive(Deserialize)]
struct ModrinthIndex {
    #[serde(default)]
    name: String,
    #[serde(default)]
    version_id: String,
    #[serde(default)]
    files: Vec<ModrinthFile>,
    #[serde(default)]
    dependencies: std::collections::HashMap<String, String>,
}

#[derive(Deserialize)]
struct ModrinthFile {
    path: String,
    #[serde(default)]
    downloads: Vec<String>,
    #[serde(default)]
    hashes: std::collections::HashMap<String, String>,
    #[serde(default)]
    file_size: u64,
}

#[derive(Deserialize)]
struct CurseManifest {
    #[serde(default)]
    name: String,
    #[serde(default)]
    version: String,
    #[serde(default)]
    minecraft: CurseMinecraft,
    #[serde(default)]
    files: Vec<CurseFile>,
}

#[derive(Deserialize, Default)]
struct CurseMinecraft {
    #[serde(default)]
    version: String,
    #[serde(default, rename = "modLoaders")]
    mod_loaders: Vec<CurseLoader>,
}

#[derive(Deserialize, Default)]
struct CurseLoader {
    #[serde(default)]
    id: String,
}

#[derive(Deserialize, Default)]
struct CurseFile {
    #[serde(default, rename = "projectID")]
    project_id: u64,
    #[serde(default, rename = "fileID")]
    file_id: u64,
    #[serde(default)]
    required: bool,
}

#[derive(Deserialize)]
struct NoriskProfile {
    #[serde(default)]
    name: String,
    #[serde(default, alias = "gameVersion")]
    game_version: String,
    #[serde(default)]
    loader: serde_json::Value,
    #[serde(default)]
    mods: Vec<NoriskMod>,
}

/// Current NoRisk packs put the project in a nested object; older/simpler
/// packs still use a plain `"source": "modrinth"` string.
#[derive(Deserialize)]
#[serde(untagged)]
enum NoriskSource {
    Text(String),
    Object(NoriskSourceObject),
}

#[derive(Deserialize, Default)]
struct NoriskSourceObject {
    #[serde(default, rename = "type")]
    kind: String,
    #[serde(default, alias = "projectId")]
    project_id: Option<String>,
    #[serde(default, alias = "projectSlug")]
    project_slug: Option<String>,
    #[serde(default, alias = "versionId")]
    version_id: Option<String>,
    #[serde(default, alias = "fileId")]
    file_id: Option<String>,
    #[serde(default, alias = "fileName")]
    file_name: Option<String>,
    #[serde(default, alias = "downloadUrl")]
    download_url: Option<String>,
}

#[derive(Deserialize, Default)]
struct NoriskMod {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    display_name: Option<String>,
    #[serde(default, alias = "fileName")]
    file_name: Option<String>,
    #[serde(default)]
    file_name_override: Option<String>,
    #[serde(default)]
    enabled: Option<bool>,
    #[serde(default)]
    source: Option<NoriskSource>,
    #[serde(default, alias = "projectId")]
    project_id: Option<String>,
    #[serde(default, alias = "projectSlug")]
    project_slug: Option<String>,
    #[serde(default, alias = "versionId")]
    version_id: Option<String>,
    #[serde(default, alias = "downloadUrl")]
    download_url: Option<String>,
    #[serde(default)]
    version: Option<String>,
}

impl NoriskMod {
    fn parts(&self) -> (String, Option<String>, Option<String>, Option<String>, Option<String>) {
        match &self.source {
            Some(NoriskSource::Text(kind)) => (
                kind.to_lowercase(),
                self.project_slug.clone().or(self.project_id.clone()),
                self.version_id.clone(),
                self.file_name_override
                    .clone()
                    .or(self.file_name.clone()),
                self.download_url.clone(),
            ),
            Some(NoriskSource::Object(source)) => (
                source.kind.to_lowercase(),
                source
                    .project_id
                    .clone()
                    .or(source.project_slug.clone())
                    .or(self.project_slug.clone())
                    .or(self.project_id.clone()),
                source.version_id.clone().or(source.file_id.clone()).or(self.version_id.clone()),
                self.file_name_override
                    .clone()
                    .or(source.file_name.clone())
                    .or(self.file_name.clone()),
                source.download_url.clone().or(self.download_url.clone()),
            ),
            None => (
                "".into(),
                self.project_slug.clone().or(self.project_id.clone()),
                self.version_id.clone(),
                self.file_name_override
                    .clone()
                    .or(self.file_name.clone()),
                self.download_url.clone(),
            ),
        }
    }
}

fn loader_from_mrpack(deps: &std::collections::HashMap<String, String>) -> (String, Option<String>, String) {
    if let Some(v) = deps.get("fabric-loader") {
        return ("fabric".into(), Some(v.clone()), "fabric".into());
    }
    if let Some(v) = deps.get("quilt-loader") {
        return ("fabric".into(), Some(v.clone()), "quilt".into());
    }
    if let Some(v) = deps.get("neoforge") {
        return ("neoforge".into(), Some(v.clone()), "neoforge".into());
    }
    if let Some(v) = deps.get("forge") {
        return ("neoforge".into(), Some(v.clone()), "forge".into());
    }
    ("vanilla".into(), None, "vanilla".into())
}

pub fn import_pack(path: &Path, instance: &Path) -> Result<ImportedPack, String> {
    let file = std::fs::File::open(path).map_err(|e| format!("cannot open pack: {e}"))?;
    let mut archive = zip::ZipArchive::new(file).map_err(|e| format!("pack is not a zip archive: {e}"))?;
    let names = zip_entry_names(&mut archive);
    let has_mrpack = names.iter().any(|n| n == "modrinth.index.json");
    let has_curse = names.iter().any(|n| n == "manifest.json");
    let has_norisk = names.iter().any(|n| n == "profile.json");
    let has_ours = names.iter().any(|n| n == "weavepack.json");

    if has_ours {
        let text = read_zip_json(&mut archive, "weavepack.json")
            .ok_or("weavepack.json could not be read")?;
        let pack: ImportedPack =
            serde_json::from_str(&text).map_err(|e| format!("invalid weavepack.json: {e}"))?;
        let overrides = extract_overrides(&mut archive, instance)?;
        return Ok(ImportedPack { overrides, format: "weavepack".into(), ..pack });
    }

    if has_mrpack {
        let text = read_zip_json(&mut archive, "modrinth.index.json")
            .ok_or("modrinth.index.json could not be read")?;
        let index: ModrinthIndex =
            serde_json::from_str(&text).map_err(|e| format!("invalid modrinth.index.json: {e}"))?;
        let minecraft = index
            .dependencies
            .get("minecraft")
            .cloned()
            .unwrap_or_else(|| "1.21.1".into());
        let (loader, loader_version, _kind) = loader_from_mrpack(&index.dependencies);
        let mut mods = Vec::new();
        let mut notes = Vec::new();
        for file in index.files {
            if !file.path.starts_with("mods/") {
                continue;
            }
            let filename = file.path.trim_start_matches("mods/").to_string();
            if file.downloads.is_empty() {
                notes.push(format!("{filename} has no download url"));
                continue;
            }
            mods.push(ProfileMod {
                id: new_id(),
                name: filename.trim_end_matches(".jar").to_string(),
                source: "url".into(),
                slug: None,
                version_id: None,
                version: None,
                file_name: Some(filename),
                enabled: true,
                icon: None,
                url: Some(file.downloads[0].clone()),
                from_preset: false,
            });
            let _ = (&file.hashes, file.file_size);
        }
        let overrides = extract_overrides(&mut archive, instance)?;
        return Ok(ImportedPack {
            name: if index.name.is_empty() { index.version_id } else { index.name },
            loader,
            loader_version,
            minecraft,
            mods,
            overrides,
            format: "modrinth".into(),
            notes,
        });
    }

    if has_curse {
        let text = read_zip_json(&mut archive, "manifest.json").ok_or("manifest.json could not be read")?;
        let manifest: CurseManifest =
            serde_json::from_str(&text).map_err(|e| format!("invalid CurseForge manifest: {e}"))?;
        let loader_id = manifest
            .minecraft
            .mod_loaders
            .first()
            .map(|l| l.id.clone())
            .unwrap_or_default();
        let (loader, loader_version) = if let Some(rest) = loader_id.strip_prefix("fabric-") {
            ("fabric".to_string(), Some(rest.to_string()))
        } else if let Some(rest) = loader_id.strip_prefix("quilt-") {
            ("fabric".to_string(), Some(rest.to_string()))
        } else if let Some(rest) = loader_id.strip_prefix("neoforge-") {
            ("neoforge".to_string(), Some(rest.to_string()))
        } else if let Some(rest) = loader_id.strip_prefix("forge-") {
            ("neoforge".to_string(), Some(rest.to_string()))
        } else {
            ("vanilla".to_string(), None)
        };
        let mut mods = Vec::new();
        let mut notes = Vec::new();
        for file in manifest.files {
            if !file.required {
                continue;
            }
            mods.push(ProfileMod {
                id: new_id(),
                name: format!("CurseForge {}", file.project_id),
                source: "curseforge".into(),
                slug: Some(format!("{}:{}", file.project_id, file.file_id)),
                version_id: None,
                version: None,
                file_name: None,
                enabled: false,
                icon: None,
                url: None,
                from_preset: false,
            });
        }
        if !mods.is_empty() {
            notes.push(
                "CurseForge pack: mods with numeric ids need a CurseForge API key to download. Overrides were applied."
                    .into(),
            );
        }
        let overrides = extract_overrides(&mut archive, instance)?;
        return Ok(ImportedPack {
            name: if manifest.name.is_empty() {
                format!("CurseForge pack {}", manifest.version)
            } else {
                manifest.name
            },
            loader,
            loader_version,
            minecraft: manifest.minecraft.version,
            mods,
            overrides,
            format: "curseforge".into(),
            notes,
        });
    }

    if has_norisk {
        let text = read_zip_json(&mut archive, "profile.json").ok_or("profile.json could not be read")?;
        let profile: NoriskProfile =
            serde_json::from_str(&text).map_err(|e| format!("invalid NoRisk profile.json: {e}"))?;
        let loader = match &profile.loader {
            serde_json::Value::String(s) => s.to_lowercase(),
            serde_json::Value::Object(map) => map
                .get("type")
                .and_then(|v| v.as_str())
                .unwrap_or("vanilla")
                .to_lowercase(),
            _ => "vanilla".into(),
        };
        let loader = if loader.contains("neo") {
            "neoforge".to_string()
        } else if loader.contains("fabric") {
            "fabric".to_string()
        } else if loader.contains("forge") {
            "forge".to_string()
        } else {
            "vanilla".to_string()
        };
        let mods: Vec<ProfileMod> = profile
            .mods
            .iter()
            .map(|m| {
                let (kind, project, version_id, file_name, url) = m.parts();
                // A direct file URL is the most reliable path and needs no API
                // key. NoRisk supplies one for both Modrinth and CurseForge.
                let source = match kind.as_str() {
                    "curse_forge" | "curseforge" if url.is_some() => "url".to_string(),
                    "curse_forge" | "curseforge" => "curseforge".to_string(),
                    "modrinth" => "modrinth".to_string(),
                    _ if url.is_some() => "url".to_string(),
                    _ => "modrinth".to_string(),
                };
                let name = m
                    .display_name
                    .clone()
                    .or_else(|| m.name.clone())
                    .or_else(|| {
                        file_name
                            .as_deref()
                            .map(|file| file.trim_end_matches(".jar").to_string())
                    })
                    .unwrap_or_else(|| "Mod".into());
                ProfileMod {
                    id: new_id(),
                    name,
                    source,
                    slug: project,
                    version_id,
                    version: m.version.clone(),
                    file_name,
                    enabled: m.enabled.unwrap_or(true),
                    icon: None,
                    url,
                    from_preset: false,
                }
            })
            .collect();
        let overrides = extract_overrides(&mut archive, instance)?;
        return Ok(ImportedPack {
            name: if profile.name.is_empty() {
                "NoRisk pack".into()
            } else {
                profile.name
            },
            loader: loader.clone(),
            // The pack's loader_version is often not a real NeoForge version
            // (this one says 0.20.1), so let the installer pick the line's build.
            loader_version: None,
            minecraft: if profile.game_version.is_empty() {
                "1.21.1".into()
            } else {
                profile.game_version
            },
            mods,
            overrides,
            format: "norisk".into(),
            notes: vec!["NoRisk pack imported: bundled overrides were applied.".into()],
        });
    }

    Err("Unrecognised pack. Supported: .weave, .mrpack, CurseForge .zip, .noriskpack".into())
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct PresetFile {
    pub format: String,
    pub version: u32,
    pub preset: Preset,
}

/// Shareable single-file preset (.json), and the manifest inside an .weave pack.
pub fn write_preset_file(preset: &Preset, path: &Path) -> Result<(), String> {
    let payload = PresetFile {
        format: "weavepreset".into(),
        version: 1,
        preset: preset.clone(),
    };
    let text = serde_json::to_string_pretty(&payload).map_err(|e| e.to_string())?;
    std::fs::write(path, text).map_err(|e| format!("cannot write preset: {e}"))
}

pub fn read_preset_file(path: &Path) -> Result<Preset, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("cannot read preset: {e}"))?;
    let mut preset: Preset = if let Ok(payload) = serde_json::from_str::<PresetFile>(&text) {
        payload.preset
    } else {
        serde_json::from_str::<Preset>(&text).map_err(|e| format!("invalid preset json: {e}"))?
    };
    if preset.loader.is_empty() {
        preset.loader = "fabric".into();
    }
    if preset.minecraft.is_empty() {
        preset.minecraft = "1.21.1".into();
    }
    if preset.id.is_empty() || preset.source != "seed" {
        preset.id = new_id();
    }
    preset.source = "imported".into();
    preset.updated = now();
    if preset.name.trim().is_empty() {
        preset.name = "Imported preset".into();
    }
    Ok(preset)
}

/// Copies the instance's mods folder into `overrides/mods` inside an archive.
fn add_mods_override<W: Write + std::io::Seek>(
    zip: &mut zip::ZipWriter<W>,
    instance: &Path,
) -> Result<(), String> {
    let mods = instance.join("mods");
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    if let Ok(entries) = std::fs::read_dir(&mods) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("jar") {
                continue;
            }
            let name = entry.file_name().to_string_lossy().to_string();
            let mut file = std::fs::File::open(&path).map_err(|e| e.to_string())?;
            zip.start_file(format!("overrides/mods/{name}"), options)
                .map_err(|e| e.to_string())?;
            std::io::copy(&mut file, zip).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

pub async fn export_pack(
    http: &reqwest::Client,
    profile: &Profile,
    instance: &Path,
    format: &str,
    path: &Path,
    include_configs: bool,
) -> Result<PathBuf, String> {
    let file = std::fs::File::create(path).map_err(|e| format!("cannot create pack file: {e}"))?;
    let mut zip = zip::ZipWriter::new(file);
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);

    let pack = ImportedPack {
        name: profile.name.clone(),
        loader: profile.loader.clone(),
        loader_version: profile.loader_version.clone(),
        minecraft: profile.minecraft.clone(),
        mods: profile.mods.clone(),
        overrides: 0,
        format: format.to_string(),
        notes: Vec::new(),
    };

    match format {
        "curseforge" => {
            let mut manifest = serde_json::Map::new();
            manifest.insert("manifestType".into(), "minecraftModpack".into());
            manifest.insert("manifestVersion".into(), 1.into());
            manifest.insert("name".into(), profile.name.clone().into());
            manifest.insert("version".into(), "1.0.0".into());
            manifest.insert("author".into(), "Weave".into());
            manifest.insert(
                "minecraft".into(),
                serde_json::json!({
                    "version": profile.minecraft,
                    "modLoaders": [{
                        "id": match profile.loader.as_str() {
                            "fabric" => format!("fabric-{}", profile.loader_version.clone().unwrap_or_default()),
                            "neoforge" => format!("neoforge-{}", profile.loader_version.clone().unwrap_or_default()),
                            _ => "vanilla".to_string(),
                        },
                        "primary": true
                    }]
                }),
            );
            manifest.insert("files".into(), serde_json::Value::Array(vec![]));
            let text = serde_json::to_string_pretty(&manifest).map_err(|e| e.to_string())?;
            zip.start_file("manifest.json", options).map_err(|e| e.to_string())?;
            zip.write_all(text.as_bytes()).map_err(|e| e.to_string())?;
            add_mods_override(&mut zip, instance)?;
        }
        "modrinth" => {
            let mut files = Vec::new();
            for entry in profile.mods.iter().filter(|m| m.enabled) {
                let Some(version_id) = entry.version_id.clone() else { continue };
                let Ok(version) = crate::modrinth::version_by_id(http, &version_id).await else {
                    continue;
                };
                let Some(file_info) = version.file else { continue };
                let mut hashes = serde_json::Map::new();
                if let Some(sha1) = file_info.sha1 {
                    hashes.insert("sha1".into(), sha1.into());
                }
                files.push(serde_json::json!({
                    "path": format!("mods/{}", file_info.filename),
                    "hashes": hashes,
                    "downloads": [file_info.url],
                    "fileSize": file_info.size,
                }));
            }
            let mut dependencies = serde_json::Map::new();
            dependencies.insert("minecraft".into(), profile.minecraft.clone().into());
            if profile.loader == "fabric" {
                dependencies.insert(
                    "fabric-loader".into(),
                    profile.loader_version.clone().unwrap_or_default().into(),
                );
            } else if profile.loader == "neoforge" {
                dependencies.insert(
                    "neoforge".into(),
                    profile.loader_version.clone().unwrap_or_default().into(),
                );
            }
            let index = serde_json::json!({
                "formatVersion": 1,
                "game": "minecraft",
                "versionId": "1.0.0",
                "name": profile.name,
                "summary": "Exported from Weave Launcher",
                "files": files,
                "dependencies": dependencies,
            });
            let text = serde_json::to_string_pretty(&index).map_err(|e| e.to_string())?;
            zip.start_file("modrinth.index.json", options).map_err(|e| e.to_string())?;
            zip.write_all(text.as_bytes()).map_err(|e| e.to_string())?;
        }
        "noriskpack" | "norisk" => {
            let mods: Vec<serde_json::Value> = profile
                .mods
                .iter()
                .map(|m| {
                    serde_json::json!({
                        "name": m.name,
                        "fileName": m.file_name,
                        "projectSlug": m.slug,
                        "projectId": m.slug,
                        "source": m.source,
                    })
                })
                .collect();
            let loader = if profile.loader == "vanilla" {
                serde_json::json!({ "type": "vanilla" })
            } else {
                serde_json::json!({
                    "type": profile.loader,
                    "version": profile.loader_version,
                })
            };
            let manifest = serde_json::json!({
                "name": profile.name,
                "gameVersion": profile.minecraft,
                "loader": loader,
                "mods": mods,
            });
            let text = serde_json::to_string_pretty(&manifest).map_err(|e| e.to_string())?;
            zip.start_file("profile.json", options)
                .map_err(|e| e.to_string())?;
            zip.write_all(text.as_bytes()).map_err(|e| e.to_string())?;
            add_mods_override(&mut zip, instance)?;
        }
        _ => {
            // our own format: manifest plus bundled mod jars so it works offline
            let text = serde_json::to_string_pretty(&pack).map_err(|e| e.to_string())?;
            zip.start_file("weavepack.json", options).map_err(|e| e.to_string())?;
            zip.write_all(text.as_bytes()).map_err(|e| e.to_string())?;
            add_mods_override(&mut zip, instance)?;
        }
    }

    if include_configs {
        for dir in ["config", "resourcepacks", "shaderpacks"] {
            add_dir_override(&mut zip, instance, dir)?;
        }
        let options_txt = instance.join("options.txt");
        if let Ok(mut file) = std::fs::File::open(&options_txt) {
            zip.start_file("overrides/options.txt", options)
                .map_err(|e| e.to_string())?;
            std::io::copy(&mut file, &mut zip).map_err(|e| e.to_string())?;
        }
    }

    zip.finish().map_err(|e| format!("cannot finish pack: {e}"))?;
    Ok(path.to_path_buf())
}

fn add_dir_override<W: Write + std::io::Seek>(
    zip: &mut zip::ZipWriter<W>,
    instance: &Path,
    dir_name: &str,
) -> Result<(), String> {
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    let root = instance.join(dir_name);
    if !root.is_dir() {
        return Ok(());
    }
    let mut stack = vec![root.clone()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
                continue;
            }
            let Ok(relative) = path.strip_prefix(instance) else {
                continue;
            };
            let Ok(mut file) = std::fs::File::open(&path) else {
                continue;
            };
            let name = format!("overrides/{}", relative.to_string_lossy().replace('\\', "/"));
            zip.start_file(name, options).map_err(|e| e.to_string())?;
            std::io::copy(&mut file, zip).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

/// Reads a preset straight out of a pack file so it can be shared as a preset.
pub fn preset_from_pack(path: &Path) -> Result<Preset, String> {
    let tmp = std::env::temp_dir().join(format!("weave-preset-{}", new_id()));
    let pack = import_pack(path, &tmp)?;
    let _ = std::fs::remove_dir_all(&tmp);
    Ok(Preset {
        id: new_id(),
        family: None,
        name: pack.name,
        loader: pack.loader,
        minecraft: pack.minecraft,
        description: Some(format!("Imported from a {} pack", pack.format)),
        mods: pack
            .mods
            .into_iter()
            .map(|m| crate::store::PresetMod {
                name: m.name.clone(),
                title: m.name,
                source: m.source,
                slug: m.slug,
                version_id: m.version_id,
                url: m.url,
                description: None,
            })
            .collect(),
        is_latest_target: false,
        source: "imported".into(),
        updated: now(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Current NoRisk packs (`.noriskpack`) use snake_case root fields and a
    /// nested `source` object with a direct download URL. They also can put
    /// override jars in a version subfolder, which Minecraft never scans.
    #[test]
    fn a_real_norisk_profile_and_nested_override_jar_are_imported() {
        let root = std::env::temp_dir().join(format!(
            "weave-norisk-test-{}",
            crate::store::new_id()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let pack_path = root.join("Überraschung.noriskpack");
        let target = root.join("instance");
        std::fs::create_dir_all(&target).unwrap();
        let profile = serde_json::json!({
            "name": "Überraschung",
            "game_version": "1.21.1",
            "loader": "neoforge",
            "loader_version": "0.20.1 (stable)",
            "mods": [
                {
                    "source": {
                        "type": "modrinth",
                        "project_id": "AANobbMI",
                        "version_id": "bTgVRS6I",
                        "file_name": "sodium-neoforge.jar",
                        "download_url": "https://cdn.modrinth.com/data/AANobbMI/versions/bTgVRS6I/sodium.jar",
                        "file_hash_sha1": "abc"
                    },
                    "enabled": true,
                    "display_name": "Sodium",
                    "version": "mc1.21.1-0.8.14"
                },
                {
                    "source": {
                        "type": "curse_forge",
                        "project_id": "226410",
                        "file_id": "6611984",
                        "file_name": "ProjectE.jar",
                        "download_url": "https://edge.forgecdn.net/files/6611/984/ProjectE.jar"
                    },
                    "enabled": false,
                    "display_name": "ProjectE"
                },
                {
                    "name": "Legacy",
                    "source": "modrinth",
                    "projectId": "legacyid",
                    "versionId": "legacyversion",
                    "fileName": "legacy.jar"
                }
            ]
        });
        let file = std::fs::File::create(&pack_path).unwrap();
        let mut zip = zip::ZipWriter::new(file);
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        zip.start_file("profile.json", options).unwrap();
        zip.write_all(profile.to_string().as_bytes()).unwrap();
        zip.start_file("overrides/mods/root.jar", options).unwrap();
        zip.write_all(b"jar").unwrap();
        zip.start_file("overrides/mods/nrc-1.21.1-neoforge/nested.jar", options)
            .unwrap();
        zip.write_all(b"jar").unwrap();
        zip.finish().unwrap();

        let imported = import_pack(&pack_path, &target).unwrap();
        assert_eq!(imported.format, "norisk");
        assert_eq!(imported.name, "Überraschung");
        assert_eq!(imported.loader, "neoforge");
        assert!(imported.loader_version.is_none());
        assert_eq!(imported.minecraft, "1.21.1");
        assert_eq!(imported.mods.len(), 3);
        let sodium = &imported.mods[0];
        assert_eq!(sodium.name, "Sodium");
        assert_eq!(sodium.source, "modrinth");
        assert_eq!(sodium.slug.as_deref(), Some("AANobbMI"));
        assert_eq!(sodium.version_id.as_deref(), Some("bTgVRS6I"));
        assert_eq!(sodium.file_name.as_deref(), Some("sodium-neoforge.jar"));
        assert!(sodium.url.as_deref().unwrap().contains("cdn.modrinth.com"));
        let project_e = &imported.mods[1];
        assert_eq!(project_e.name, "ProjectE");
        assert_eq!(project_e.source, "url");
        assert_eq!(project_e.version_id.as_deref(), Some("6611984"));
        assert!(!project_e.enabled);
        let legacy = &imported.mods[2];
        assert_eq!(legacy.source, "modrinth");
        assert_eq!(legacy.slug.as_deref(), Some("legacyid"));
        assert_eq!(legacy.version_id.as_deref(), Some("legacyversion"));
        assert_eq!(legacy.file_name.as_deref(), Some("legacy.jar"));
        assert!(target.join("mods/root.jar").exists());
        assert!(
            target.join("mods/nested.jar").exists(),
            "nested NoRisk mod jars must be flattened into mods/"
        );
        assert!(!target.join("mods/nrc-1.21.1-neoforge/nested.jar").exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The Weave pack is a zip with `weavepack.json` inside. Its public name is
    /// `.weave`, so the round trip must not depend on the file extension.
    #[tokio::test]
    async fn an_weave_pack_round_trips_through_export_and_import() {
        let root = std::env::temp_dir().join(format!(
            "weave-pack-test-{}",
            crate::store::new_id()
        ));
        let source = root.join("source");
        let target = root.join("target");
        std::fs::create_dir_all(source.join("mods")).unwrap();
        std::fs::write(source.join("mods").join("sodium.jar"), b"jar").unwrap();
        let profile = Profile {
            id: "p1".into(),
            name: "Round trip".into(),
            loader: "fabric".into(),
            loader_version: Some("0.16.9".into()),
            minecraft: "1.21.1".into(),
            mods: vec![ProfileMod {
                id: "m1".into(),
                name: "Sodium".into(),
                source: "modrinth".into(),
                slug: Some("sodium".into()),
                version_id: Some("abc123".into()),
                file_name: Some("sodium.jar".into()),
                ..ProfileMod::default()
            }],
            ..Profile::default()
        };
        let pack_path = root.join("Round trip.weave");
        let http = reqwest::Client::new();
        export_pack(&http, &profile, &source, "weavepack", &pack_path, true)
            .await
            .unwrap();
        assert!(pack_path.exists());

        std::fs::create_dir_all(&target).unwrap();
        let imported = import_pack(&pack_path, &target).unwrap();
        assert_eq!(imported.format, "weavepack");
        assert_eq!(imported.name, "Round trip");
        assert_eq!(imported.loader, "fabric");
        assert_eq!(imported.loader_version.as_deref(), Some("0.16.9"));
        assert_eq!(imported.minecraft, "1.21.1");
        assert_eq!(imported.mods.len(), 1);
        assert_eq!(imported.mods[0].name, "Sodium");
        assert_eq!(imported.mods[0].version_id.as_deref(), Some("abc123"));
        assert!(
            target.join("mods").join("sodium.jar").exists(),
            "the bundled mod jar should be extracted on import"
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}
