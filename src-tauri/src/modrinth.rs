use crate::store::{new_id, Preset, PresetMod, ProfileMod};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::Path;

const API: &str = "https://api.modrinth.com/v2";

/// What kind of project a search, version lookup or install is for. Mods keep
/// their loader facet; resource packs and shaders ignore the profile loader.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContentKind {
    Mod,
    ResourcePack,
    Shader,
}

impl ContentKind {
    pub fn parse(value: &str) -> Result<Self, String> {
        match value {
            "mod" => Ok(Self::Mod),
            "resourcepack" | "resource_pack" | "resource-pack" => Ok(Self::ResourcePack),
            "shader" | "shaderpack" | "shader_pack" | "shader-pack" => Ok(Self::Shader),
            other => Err(format!("unknown content kind: {other}")),
        }
    }

    fn project_type(self) -> &'static str {
        match self {
            Self::Mod => "mod",
            Self::ResourcePack => "resourcepack",
            Self::Shader => "shader",
        }
    }

    pub fn folder(self) -> &'static str {
        match self {
            Self::Mod => "mods",
            Self::ResourcePack => "resourcepacks",
            Self::Shader => "shaderpacks",
        }
    }
}

fn user_agent() -> String {
    format!(
        "WeaveLauncher/{}",
        env!("CARGO_PKG_VERSION")
    )
}

#[derive(Deserialize)]
struct RawHit {
    project_id: String,
    slug: String,
    title: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    icon_url: Option<String>,
    #[serde(default)]
    downloads: u64,
    #[serde(default)]
    author: String,
    #[serde(default)]
    categories: Vec<String>,
    #[serde(default)]
    versions: Vec<String>,
}

/// The project endpoint uses `id` (not `project_id`) and has no `author` field,
/// unlike search hits. Keeping it separate is what makes icons resolve.
#[derive(Deserialize)]
struct RawProject {
    id: String,
    #[serde(default)]
    slug: String,
    title: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    icon_url: Option<String>,
    #[serde(default)]
    downloads: u64,
    #[serde(default)]
    categories: Vec<String>,
    #[serde(default)]
    versions: Vec<String>,
}

#[derive(Deserialize)]
struct RawProjectId {
    id: String,
}

#[derive(Deserialize)]
struct RawSearch {
    hits: Vec<RawHit>,
    #[serde(default)]
    total_hits: u64,
    #[serde(default)]
    offset: u64,
    #[serde(default)]
    limit: u64,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ModHit {
    pub project_id: String,
    pub slug: String,
    pub title: String,
    pub description: String,
    pub icon_url: Option<String>,
    pub downloads: u64,
    pub author: String,
    pub categories: Vec<String>,
    pub versions: Vec<String>,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct SearchPage {
    pub hits: Vec<ModHit>,
    pub total: u64,
    pub offset: u64,
    pub limit: u64,
}

/// A Weave profile accepts both ecosystems; its Fabric mods are run through the
/// Connector bridge installed into `mods/`.
fn is_weave(loader: &str) -> bool {
    loader.eq_ignore_ascii_case("weave")
}

fn loader_matches(loader: &str, candidate: &str) -> bool {
    if is_weave(loader) {
        candidate.eq_ignore_ascii_case("fabric") || candidate.eq_ignore_ascii_case("neoforge")
    } else {
        candidate.eq_ignore_ascii_case(loader)
    }
}

pub async fn search_kind(
    http: &reqwest::Client,
    query: &str,
    loader: &str,
    mc: &str,
    offset: u64,
    kind: ContentKind,
) -> Result<SearchPage, String> {
    let mut facets: Vec<Vec<String>> = vec![vec![format!("project_type:{}", kind.project_type())]];
    if kind == ContentKind::Mod && !loader.is_empty() && loader != "vanilla" {
        if is_weave(loader) {
            // Modrinth facets are OR within one inner array.
            facets.push(vec!["categories:fabric".into(), "categories:neoforge".into()]);
        } else {
            facets.push(vec![format!("categories:{loader}")]);
        }
    }
    if !mc.is_empty() {
        facets.push(vec![format!("versions:{mc}")]);
    }
    let url = format!(
        "{API}/search?query={}&limit=20&offset={}&facets={}",
        urlencode(query),
        offset,
        urlencode(&serde_json::to_string(&facets).unwrap_or_else(|_| "[]".into()))
    );
    let raw: RawSearch = http
        .get(&url)
        .header("User-Agent", user_agent())
        .send()
        .await
        .map_err(|e| format!("Modrinth search failed: {e}"))?
        .error_for_status()
        .map_err(|e| format!("Modrinth search error: {e}"))?
        .json()
        .await
        .map_err(|e| format!("Modrinth search response invalid: {e}"))?;
    Ok(SearchPage {
        hits: raw
            .hits
            .into_iter()
            .map(|h| ModHit {
                project_id: h.project_id,
                slug: h.slug,
                title: h.title,
                description: h.description,
                icon_url: h.icon_url,
                downloads: h.downloads,
                author: h.author,
                categories: h.categories,
                versions: h.versions,
            })
            .collect(),
        total: raw.total_hits,
        offset: raw.offset,
        limit: raw.limit,
    })
}

pub async fn search(
    http: &reqwest::Client,
    query: &str,
    loader: &str,
    mc: &str,
    offset: u64,
) -> Result<SearchPage, String> {
    search_kind(http, query, loader, mc, offset, ContentKind::Mod).await
}

#[derive(Deserialize, Clone, Debug)]
struct RawFile {
    #[serde(default)]
    url: String,
    #[serde(default)]
    filename: String,
    #[serde(default)]
    primary: bool,
    #[serde(default)]
    size: u64,
    #[serde(default)]
    hashes: std::collections::HashMap<String, String>,
}

#[derive(Deserialize, Clone, Debug)]
struct RawDependency {
    #[serde(default)]
    version_id: Option<String>,
    #[serde(default)]
    project_id: Option<String>,
    #[serde(default)]
    dependency_type: String,
}

#[derive(Deserialize, Clone, Debug)]
struct RawVersion {
    id: String,
    #[serde(default)]
    project_id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    version_number: String,
    #[serde(default)]
    version_type: String,
    #[serde(default)]
    loaders: Vec<String>,
    #[serde(default)]
    game_versions: Vec<String>,
    #[serde(default)]
    date_published: String,
    #[serde(default)]
    files: Vec<RawFile>,
    #[serde(default)]
    dependencies: Vec<RawDependency>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ModFile {
    pub url: String,
    pub filename: String,
    pub size: u64,
    pub sha1: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ModDependency {
    pub project_id: Option<String>,
    pub version_id: Option<String>,
    pub dependency_type: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ModVersion {
    pub id: String,
    pub project_id: String,
    pub name: String,
    pub version_number: String,
    pub version_type: String,
    pub loaders: Vec<String>,
    pub game_versions: Vec<String>,
    pub date_published: String,
    pub file: Option<ModFile>,
    /// `required_projects`/`required_versions` keep their old shape for the
    /// frontend and presets; this keeps the project and exact version of each
    /// dependency paired together for installs made from the Mods page.
    #[serde(default)]
    pub dependencies: Vec<ModDependency>,
    pub required_projects: Vec<String>,
    pub required_versions: Vec<String>,
}

impl RawVersion {
    fn into_out(self) -> ModVersion {
        let file = self
            .files
            .iter()
            .find(|f| f.primary)
            .or_else(|| self.files.first())
            .map(|f| ModFile {
                url: f.url.clone(),
                filename: f.filename.clone(),
                size: f.size,
                sha1: f.hashes.get("sha1").cloned(),
            });
        let dependencies: Vec<ModDependency> = self
            .dependencies
            .iter()
            .filter(|d| d.dependency_type == "required")
            .map(|d| ModDependency {
                project_id: d.project_id.clone(),
                version_id: d.version_id.clone(),
                dependency_type: d.dependency_type.clone(),
            })
            .collect();
        ModVersion {
            id: self.id,
            project_id: self.project_id,
            name: self.name,
            version_number: self.version_number,
            version_type: self.version_type,
            loaders: self.loaders,
            game_versions: self.game_versions,
            date_published: self.date_published,
            file,
            required_projects: dependencies
                .iter()
                .filter_map(|d| d.project_id.clone())
                .collect(),
            required_versions: dependencies
                .iter()
                .filter_map(|d| d.version_id.clone())
                .collect(),
            dependencies,
        }
    }
}

fn pick(
    versions: Vec<RawVersion>,
    loader: &str,
    mc: &str,
    kind: ContentKind,
) -> Option<RawVersion> {
    let matching: Vec<RawVersion> = versions
        .into_iter()
        .filter(|v| {
            let loader_ok = kind != ContentKind::Mod
                || loader.is_empty()
                || loader == "vanilla"
                || v.loaders.iter().any(|l| loader_matches(loader, l));
            let mc_ok = mc.is_empty() || v.game_versions.iter().any(|g| g == mc);
            loader_ok && mc_ok
        })
        .collect();
    let mut releases: Vec<RawVersion> = matching
        .iter()
        .filter(|v| v.version_type == "release")
        .cloned()
        .collect();
    releases.sort_by(|a, b| b.date_published.cmp(&a.date_published));
    if let Some(found) = releases.into_iter().next() {
        return Some(found);
    }
    let mut rest = matching;
    rest.sort_by(|a, b| b.date_published.cmp(&a.date_published));
    rest.into_iter().next()
}

/// Project metadata by slug or id (used for icons and titles).
pub async fn project(http: &reqwest::Client, slug: &str) -> Result<ModHit, String> {
    let raw: RawProject = http
        .get(format!("{API}/project/{slug}"))
        .header("User-Agent", user_agent())
        .send()
        .await
        .map_err(|e| format!("Modrinth unreachable: {e}"))?
        .error_for_status()
        .map_err(|e| format!("Modrinth project {slug}: {e}"))?
        .json()
        .await
        .map_err(|e| format!("Modrinth project {slug} returned junk: {e}"))?;
    Ok(ModHit {
        project_id: raw.id,
        slug: if raw.slug.is_empty() {
            slug.to_string()
        } else {
            raw.slug
        },
        title: raw.title,
        description: raw.description,
        icon_url: raw.icon_url,
        downloads: raw.downloads,
        // the project endpoint has no author; the icon/title do not need it
        author: String::new(),
        categories: raw.categories,
        versions: raw.versions,
    })
}

/// Resolves the given slugs/ids to Modrinth project ids in one request, so the
/// installer can tell whether a dependency is already part of the profile.
pub async fn project_ids(
    http: &reqwest::Client,
    slugs: &[String],
) -> Result<HashSet<String>, String> {
    if slugs.is_empty() {
        return Ok(HashSet::new());
    }
    let ids = serde_json::to_string(slugs).unwrap_or_else(|_| "[]".into());
    let raw: Vec<RawProjectId> = http
        .get(format!("{API}/projects?ids={}", urlencode(&ids)))
        .header("User-Agent", user_agent())
        .send()
        .await
        .map_err(|e| format!("Modrinth projects failed: {e}"))?
        .error_for_status()
        .map_err(|e| format!("Modrinth projects error: {e}"))?
        .json()
        .await
        .map_err(|e| format!("Modrinth projects response invalid: {e}"))?;
    Ok(raw.into_iter().map(|project| project.id).collect())
}

pub async fn versions_for_kind(
    http: &reqwest::Client,
    project: &str,
    loader: &str,
    mc: &str,
    kind: ContentKind,
) -> Result<Vec<ModVersion>, String> {
    // Resource packs and shaders have no meaningful loader facet: a Fabric
    // profile still loads a plain pack, and shaders may target Iris or OptiFine.
    let mut url = format!(
        "{API}/project/{project}/version?game_versions={}",
        urlencode(&serde_json::to_string(&[mc]).unwrap_or_else(|_| "[]".into()))
    );
    if kind == ContentKind::Mod {
        url.push_str(&format!(
            "&loaders={}",
            urlencode(
                &serde_json::to_string(&if is_weave(loader) {
                    vec!["fabric", "neoforge"]
                } else {
                    vec![loader]
                })
                .unwrap_or_else(|_| "[]".into()),
            )
        ));
    }
    let raw: Vec<RawVersion> = http
        .get(&url)
        .header("User-Agent", user_agent())
        .send()
        .await
        .map_err(|e| format!("Modrinth versions failed: {e}"))?
        .error_for_status()
        .map_err(|e| format!("Modrinth versions error: {e}"))?
        .json()
        .await
        .map_err(|e| format!("Modrinth versions response invalid: {e}"))?;
    Ok(raw.into_iter().map(|v| v.into_out()).collect())
}

pub async fn versions_for(
    http: &reqwest::Client,
    project: &str,
    loader: &str,
    mc: &str,
) -> Result<Vec<ModVersion>, String> {
    versions_for_kind(http, project, loader, mc, ContentKind::Mod).await
}

pub async fn version_by_id(http: &reqwest::Client, id: &str) -> Result<ModVersion, String> {
    let raw: RawVersion = http
        .get(format!("{API}/version/{id}"))
        .header("User-Agent", user_agent())
        .send()
        .await
        .map_err(|e| format!("Modrinth version failed: {e}"))?
        .error_for_status()
        .map_err(|e| format!("Modrinth version error: {e}"))?
        .json()
        .await
        .map_err(|e| format!("Modrinth version response invalid: {e}"))?;
    Ok(raw.into_out())
}

pub async fn best_version_kind(
    http: &reqwest::Client,
    project: &str,
    loader: &str,
    mc: &str,
    kind: ContentKind,
) -> Result<Option<ModVersion>, String> {
    let url = format!("{API}/project/{project}/version");
    let raw: Vec<RawVersion> = http
        .get(&url)
        .header("User-Agent", user_agent())
        .send()
        .await
        .map_err(|e| format!("Modrinth versions failed: {e}"))?
        .error_for_status()
        .map_err(|e| format!("Modrinth versions error: {e}"))?
        .json()
        .await
        .map_err(|e| format!("Modrinth versions response invalid: {e}"))?;
    Ok(pick(raw, loader, mc, kind).map(|v| v.into_out()))
}

pub async fn best_version(
    http: &reqwest::Client,
    project: &str,
    loader: &str,
    mc: &str,
) -> Result<Option<ModVersion>, String> {
    best_version_kind(http, project, loader, mc, ContentKind::Mod).await
}

fn urlencode(value: &str) -> String {
    let mut out = String::with_capacity(value.len() * 3);
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

type Progress<'a> = &'a (dyn Fn(&str) + Send + Sync);

/// A dependency is already satisfied when this install resolved it, the profile
/// already lists that project, or an entry carries the same slug.
fn dependency_present(
    dep: &str,
    resolved: &HashSet<String>,
    present: &HashSet<String>,
    installed: &[ProfileMod],
) -> bool {
    resolved.contains(dep)
        || present.contains(dep)
        || installed
            .iter()
            .any(|entry| entry.slug.as_deref() == Some(dep))
}

/// Scans a jar that `install_mods` just wrote. A confirmed hit is quarantined
/// before the profile records it, and the install stops with the findings.
async fn scan_download(path: &Path, label: &str) -> Result<(), String> {
    let mods_dir = path.parent().unwrap_or(path);
    let instance = mods_dir.parent().unwrap_or(mods_dir);
    let file_name = path
        .file_name()
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_default();
    let trusted = std::fs::metadata(path)
        .map(|metadata| crate::antimalware::is_trusted(instance, &file_name, metadata.len()))
        .unwrap_or(false);
    if trusted {
        return Ok(());
    }
    let scan_path = path.to_path_buf();
    let scan = tokio::task::spawn_blocking(move || crate::antimalware::scan_jar(&scan_path))
        .await
        .ok()
        .and_then(|result| result.ok());
    let Some(result) = scan.filter(|result| result.verdict == "malicious") else {
        return Ok(());
    };
    let moved = crate::antimalware::quarantine_jar(path, instance).is_some();
    let findings = result
        .findings
        .iter()
        .take(3)
        .map(|finding| finding.title.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    Err(format!(
        "Security scan blocked {label}: {findings}{}",
        if moved { " (quarantined)" } else { "" }
    ))
}

/// Downloads every enabled mod (plus required dependencies) into `mods_dir` and
/// returns the mods with their resolved version ids and file names.
pub async fn install_mods(
    http: &reqwest::Client,
    mods_dir: &Path,
    mods: &[ProfileMod],
    loader: &str,
    mc: &str,
    cf_key: Option<&str>,
    progress: Progress<'_>,
) -> Result<Vec<ProfileMod>, String> {
    tokio::fs::create_dir_all(mods_dir)
        .await
        .map_err(|e| format!("cannot create mods dir: {e}"))?;
    let mut result: Vec<ProfileMod> = mods.to_vec();
    let mut resolved: HashSet<String> = HashSet::new();
    // Project ids already represented in the profile (preset mods, manual adds).
    // Without this, a dependency such as Iris' Sodium would be appended again on
    // every install, growing the list and duplicating jars.
    let present_projects = {
        let slugs: Vec<String> = mods
            .iter()
            .filter(|entry| entry.source != "curseforge")
            .filter_map(|entry| entry.slug.clone())
            .filter(|slug| !slug.is_empty())
            .collect();
        project_ids(http, &slugs).await.unwrap_or_default()
    };

    let mut queue: Vec<usize> = Vec::new();
    for (index, entry) in mods.iter().enumerate() {
        if entry.enabled {
            queue.push(index);
        }
    }

    let mut guard = 0;
    while let Some(index) = queue.pop() {
        guard += 1;
        if guard > 400 {
            break;
        }
        let entry = result[index].clone();
        if !entry.enabled {
            continue;
        }
        // A jar the user dropped into mods/ is already on disk. Resolving its
        // mod id on Modrinth would replace it (or fail the whole launch when the
        // id has no Modrinth page), so leave local files alone.
        if entry.source == "local" {
            continue;
        }
        if entry.source == "curseforge" {
            let project = entry
                .slug
                .clone()
                .filter(|slug| !slug.is_empty() && slug.chars().all(|c| c.is_ascii_digit()))
                .or_else(|| {
                    entry
                        .url
                        .as_deref()
                        .and_then(crate::curseforge::slug_from_url)
                })
                .or_else(|| entry.slug.clone().filter(|slug| !slug.is_empty()));
            let Some(project) = project else {
                progress(&format!(
                    "{}: no CurseForge project attached, install it manually",
                    entry.name
                ));
                continue;
            };
            let key = crate::curseforge::key(cf_key);
            // A page slug is not an id, so look it up first. The exact slug
            // lookup matters: free-text search misses pages like ProjectE.
            let project_id = if project.chars().all(|c| c.is_ascii_digit()) {
                project
            } else {
                match crate::curseforge::project_by_slug(http, &key, &project).await {
                    Ok(Some(hit)) => hit.project_id,
                    Ok(None) => {
                        progress(&format!("{}: not found on CurseForge", entry.name));
                        continue;
                    }
                    Err(e) => {
                        progress(&format!("{}: {e}", entry.name));
                        continue;
                    }
                }
            };

            let versions = match crate::curseforge::files(http, &key, &project_id, loader, mc).await
            {
                Ok(versions) => versions,
                Err(e) => {
                    progress(&format!("{}: {e}", entry.name));
                    continue;
                }
            };
            let version = if let Some(id) = entry.version_id.as_ref().filter(|id| !id.is_empty()) {
                // A preset pins an exact file. Falling back to "newest" when that
                // file vanished would silently change the pack.
                match versions.iter().find(|version| &version.id == id) {
                    Some(version) => version.clone(),
                    None => {
                        progress(&format!(
                            "{}: pinned CurseForge file {id} is no longer available",
                            entry.name
                        ));
                        continue;
                    }
                }
            } else {
                match versions.into_iter().next() {
                    Some(version) => version,
                    None => {
                        progress(&format!(
                            "No CurseForge build for {} on {} {}",
                            entry.name, loader, mc
                        ));
                        continue;
                    }
                }
            };
            let Some(file) = version.file.clone() else {
                progress(&format!(
                    "{}: the author disabled API downloads, get it from its CurseForge page",
                    entry.name
                ));
                continue;
            };
            let dest = mods_dir.join(&file.filename);
            let needs_scan = std::fs::metadata(&dest)
                .map(|meta| meta.len() == 0)
                .unwrap_or(true);
            progress(&format!("Downloading {} (CurseForge)", file.filename));
            crate::mc::install::download_to(http, &file.url, &dest, file.sha1.as_deref())
                .await
                .map_err(|e| format!("{}: {e}", entry.name))?;
            if needs_scan {
                scan_download(&dest, &entry.name).await?;
            }
            result[index].version_id = Some(version.id.clone());
            result[index].version = Some(version.version_number.clone());
            result[index].file_name = Some(file.filename);
            continue;
        }
        // mods from imported packs carry a direct download url
        if let Some(url) = entry.url.clone().filter(|u| !u.is_empty()) {
            let filename = entry
                .file_name
                .clone()
                .unwrap_or_else(|| format!("{}.jar", entry.name.replace(' ', "-")));
            let dest = mods_dir.join(&filename);
            let needs_scan = std::fs::metadata(&dest)
                .map(|meta| meta.len() == 0)
                .unwrap_or(true);
            progress(&format!("Downloading {filename}"));
            crate::mc::install::download_to(http, &url, &dest, None)
                .await
                .map_err(|e| format!("{}: {e}", entry.name))?;
            if needs_scan {
                scan_download(&dest, &entry.name).await?;
            }
            result[index].file_name = Some(filename);
            continue;
        }
        let version: Option<ModVersion> =
            if let Some(id) = entry.version_id.as_ref().filter(|v| !v.is_empty()) {
                // A pinned build must be that build. Falling back to "newest" here
                // would silently change a preset when its file is unavailable.
                match version_by_id(http, id).await {
                    Ok(version) => Some(version),
                    Err(error) => {
                        progress(&format!(
                            "{}: pinned build {id} is unavailable ({error})",
                            entry.name
                        ));
                        continue;
                    }
                }
            } else if let Some(slug) = entry.slug.clone().filter(|s| !s.is_empty()) {
                match best_version(http, &slug, loader, mc).await {
                    Ok(version) => version,
                    Err(error) => {
                        progress(&format!("{}: {error}", entry.name));
                        continue;
                    }
                }
            } else {
                None
            };
        let Some(version) = version else {
            progress(&format!("No build for {} on {} {}", entry.name, loader, mc));
            continue;
        };

        if let Some(file) = version.file.clone() {
            let dest = mods_dir.join(&file.filename);
            let needs_scan = std::fs::metadata(&dest)
                .map(|meta| meta.len() == 0)
                .unwrap_or(true);
            progress(&format!("Downloading {}", file.filename));
            crate::mc::install::download_to(http, &file.url, &dest, file.sha1.as_deref())
                .await
                .map_err(|e| format!("{}: {e}", entry.name))?;
            if needs_scan {
                scan_download(&dest, &entry.name).await?;
            }
            result[index].version_id = Some(version.id.clone());
            result[index].version = Some(version.version_number.clone());
            result[index].file_name = Some(file.filename);
        }

        for dep in version.required_projects.iter() {
            if dependency_present(dep, &resolved, &present_projects, &result) {
                continue;
            }
            resolved.insert(dep.clone());
            match best_version(http, dep, loader, mc).await {
                Ok(Some(dep_version)) => {
                    if let Some(file) = dep_version.file.clone() {
                        let dest = mods_dir.join(&file.filename);
                        let needs_scan = std::fs::metadata(&dest)
                            .map(|meta| meta.len() == 0)
                            .unwrap_or(true);
                        crate::mc::install::download_to(
                            http,
                            &file.url,
                            &dest,
                            file.sha1.as_deref(),
                        )
                        .await
                        .ok();
                        if needs_scan {
                            let _ = scan_download(&dest, &dep_version.name).await;
                        }
                        // only record the dependency if the jar is really there
                        if dest.exists() {
                            result.push(ProfileMod {
                                id: new_id(),
                                name: dep_version.name.clone(),
                                source: "modrinth".into(),
                                slug: Some(dep.clone()),
                                version_id: Some(dep_version.id.clone()),
                                version: Some(dep_version.version_number.clone()),
                                file_name: Some(file.filename),
                                enabled: true,
                                icon: None,
                                url: None,
                                // a library pulled in for a preset mod belongs to the preset
                                from_preset: entry.from_preset,
                            });
                        } else {
                            progress(&format!(
                                "Could not download dependency {}",
                                dep_version.name
                            ));
                        }
                    }
                }
                Ok(None) => progress(&format!("Dependency {dep} has no build for {mc}")),
                Err(_) => {}
            }
        }
    }

    // disabled mods are renamed so the loader ignores them, without deleting files
    if let Ok(mut entries) = tokio::fs::read_dir(mods_dir).await {
        let mut on_disk: HashSet<String> = HashSet::new();
        while let Ok(Some(entry)) = entries.next_entry().await {
            on_disk.insert(entry.file_name().to_string_lossy().to_string());
        }
        for entry in result.iter() {
            let Some(name) = entry.file_name.clone() else {
                continue;
            };
            let disabled = format!("{name}.disabled");
            let path = mods_dir.join(&name);
            let disabled_path = mods_dir.join(&disabled);
            if entry.enabled {
                if on_disk.contains(&disabled) && !path.exists() {
                    let _ = tokio::fs::rename(&disabled_path, &path).await;
                }
            } else if path.exists() && !disabled_path.exists() {
                let _ = tokio::fs::rename(&path, &disabled_path).await;
            }
        }
    }

    result.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    Ok(result)
}

/// Re-resolves every mod in a preset for its pinned version so packs stay installable.
pub async fn refresh_preset(http: &reqwest::Client, preset: &Preset) -> Result<Preset, String> {
    let mut updated = preset.clone();
    for entry in updated.mods.iter_mut() {
        if entry.source != "modrinth" {
            continue;
        }
        let Some(slug) = entry.slug.clone() else {
            continue;
        };
        match best_version(http, &slug, &preset.loader, &preset.minecraft).await {
            Ok(Some(version)) => entry.version_id = Some(version.id),
            Ok(None) => entry.version_id = None,
            Err(_) => {}
        }
    }
    updated.updated = crate::store::now();
    Ok(updated)
}

/// True when two profile entries point at the same mod. CurseForge entries can
/// hold either the page slug or the numeric project id, so the slug alone is not
/// enough: the page url and the title are compared too. This keeps re-applying a
/// preset from deleting and re-downloading every CurseForge jar.
pub fn same_profile_mod(a: &ProfileMod, b: &ProfileMod) -> bool {
    let slug_matches = a
        .slug
        .as_deref()
        .zip(b.slug.as_deref())
        .map(|(x, y)| x.eq_ignore_ascii_case(y))
        .unwrap_or(false);
    let url_matches = a
        .url
        .as_deref()
        .zip(b.url.as_deref())
        .map(|(x, y)| x.eq_ignore_ascii_case(y))
        .unwrap_or(false);
    slug_matches || url_matches || a.name.eq_ignore_ascii_case(&b.name)
}

/// Whether the jar recorded on `old` can stay when `next` (the preset being
/// applied) replaces the mod list. A mod dropped from the preset, or a preset
/// that pins a different build, must lose its old jar or the instance would load
/// the old and the new copy together.
pub fn keeps_preset_jar(old: &ProfileMod, next: &[ProfileMod]) -> bool {
    match next.iter().find(|entry| same_profile_mod(entry, old)) {
        Some(entry) => entry
            .version_id
            .as_deref()
            .filter(|id| !id.is_empty())
            .map(|id| old.version_id.as_deref() == Some(id))
            .unwrap_or(false),
        None => false,
    }
}

/// Turns a preset into profile mods (pinned builds where known).
pub fn preset_to_mods(preset: &Preset) -> Vec<ProfileMod> {
    preset
        .mods
        .iter()
        .filter(|m| m.source == "modrinth" || m.source == "curseforge")
        .map(|m| ProfileMod {
            id: new_id(),
            name: m.title.clone(),
            source: m.source.clone(),
            slug: m.slug.clone(),
            version_id: m.version_id.clone(),
            version: None,
            file_name: None,
            // CurseForge mods install too now; entries that fail to resolve only
            // produce a progress message and are skipped.
            enabled: true,
            icon: None,
            url: m.url.clone(),
            from_preset: true,
        })
        .collect()
}

pub fn preset_mod_names(preset: &Preset) -> Vec<String> {
    preset.mods.iter().map(|m| m.title.clone()).collect()
}

/// Human-readable diff between two presets, used by the "what's different" view.
pub fn diff_presets(a: &Preset, b: &Preset) -> Vec<PresetDiffEntry> {
    let mut out = Vec::new();
    for mod_a in &a.mods {
        if !b.mods.iter().any(|m| same_mod(m, mod_a)) {
            out.push(PresetDiffEntry {
                name: mod_a.title.clone(),
                slug: mod_a.slug.clone(),
                description: mod_a.description.clone(),
                status: "onlyA".into(),
            });
        }
    }
    for mod_b in &b.mods {
        if !a.mods.iter().any(|m| same_mod(m, mod_b)) {
            out.push(PresetDiffEntry {
                name: mod_b.title.clone(),
                slug: mod_b.slug.clone(),
                description: mod_b.description.clone(),
                status: "onlyB".into(),
            });
        }
    }
    out.sort_by(|x, y| x.name.to_lowercase().cmp(&y.name.to_lowercase()));
    out
}

fn same_mod(a: &PresetMod, b: &PresetMod) -> bool {
    match (&a.slug, &b.slug) {
        (Some(x), Some(y)) => x.eq_ignore_ascii_case(y),
        _ => a.name.eq_ignore_ascii_case(&b.name),
    }
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct PresetDiffEntry {
    pub name: String,
    pub slug: Option<String>,
    pub description: Option<String>,
    pub status: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sodium_entry() -> ProfileMod {
        ProfileMod {
            id: "sodium".into(),
            name: "Sodium".into(),
            source: "modrinth".into(),
            slug: Some("AANobbMI".into()),
            ..ProfileMod::default()
        }
    }

    #[test]
    fn dependency_already_in_the_profile_is_not_added_again() {
        let resolved = HashSet::new();
        let installed = vec![sodium_entry()];
        assert!(dependency_present(
            "AANobbMI",
            &resolved,
            &HashSet::new(),
            &installed
        ));
    }

    #[test]
    fn dependency_resolved_in_this_install_is_not_added_again() {
        let mut resolved = HashSet::new();
        resolved.insert("AANobbMI".to_string());
        assert!(dependency_present(
            "AANobbMI",
            &resolved,
            &HashSet::new(),
            &[]
        ));
    }

    #[test]
    fn a_curseforge_page_slug_and_project_id_are_the_same_mod() {
        let installed = ProfileMod {
            id: "a".into(),
            name: "End Enchanting Table".into(),
            source: "curseforge".into(),
            slug: Some("1631223".into()),
            url: Some("https://www.curseforge.com/minecraft/mc-mods/end-enchanting-table".into()),
            ..ProfileMod::default()
        };
        let from_preset = ProfileMod {
            slug: Some("end-enchanting-table".into()),
            ..installed.clone()
        };
        assert!(same_profile_mod(&installed, &from_preset));
    }

    #[test]
    fn a_preset_jar_is_kept_only_when_the_build_is_unchanged() {
        let old = ProfileMod {
            name: "Sodium".into(),
            slug: Some("sodium".into()),
            version_id: Some("v1".into()),
            ..ProfileMod::default()
        };
        assert!(keeps_preset_jar(
            &old,
            &[ProfileMod {
                version_id: Some("v1".into()),
                ..old.clone()
            }]
        ));
        assert!(!keeps_preset_jar(
            &old,
            &[ProfileMod {
                version_id: Some("v2".into()),
                ..old.clone()
            }]
        ));
        assert!(!keeps_preset_jar(
            &old,
            &[ProfileMod {
                version_id: None,
                ..old.clone()
            }]
        ));
        assert!(!keeps_preset_jar(&old, &[]));
    }

    #[test]
    fn different_mods_are_not_considered_the_same() {
        let sodium = ProfileMod {
            name: "Sodium".into(),
            slug: Some("sodium".into()),
            ..ProfileMod::default()
        };
        let lithium = ProfileMod {
            name: "Lithium".into(),
            slug: Some("lithium".into()),
            ..ProfileMod::default()
        };
        assert!(!same_profile_mod(&sodium, &lithium));
    }

    #[test]
    fn a_new_dependency_is_installed() {
        let resolved = HashSet::new();
        let installed = vec![sodium_entry()];
        assert!(!dependency_present(
            "P7dR8mSH",
            &resolved,
            &HashSet::new(),
            &installed
        ));
    }
}
