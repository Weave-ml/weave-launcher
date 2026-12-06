use crate::modrinth::{ContentKind, ModFile, ModHit, ModVersion};
use serde::Deserialize;

const API: &str = "https://api.curseforge.com/v1";
const GAME_ID: u64 = 432;
const CLASS_MODS: u64 = 6;
const CLASS_RESOURCE_PACKS: u64 = 12;
const CLASS_SHADERS: u64 = 6552;

fn class_id(kind: ContentKind) -> u64 {
    match kind {
        ContentKind::Mod => CLASS_MODS,
        ContentKind::ResourcePack => CLASS_RESOURCE_PACKS,
        ContentKind::Shader => CLASS_SHADERS,
    }
}

/// The well-known public key that Prism Launcher, MultiMC and NoRiskClient all
/// embed (nrc ships this exact string in `integrations/curseforge.rs`). It is
/// rate limited and shared, so a user key in settings always takes priority.
pub const PUBLIC_KEY: &str = "$2a$10$bL4bIL5pUWqfcO7KQtnMReakwtfHbNKh6v1uTpKlzhwoueEJQnPnm";

pub fn key(user_key: Option<&str>) -> String {
    user_key
        .map(|value| value.trim())
        .filter(|value| !value.is_empty())
        .map(|value| value.to_string())
        .unwrap_or_else(|| PUBLIC_KEY.to_string())
}

fn loader_type(loader: &str) -> Option<u32> {
    match loader.to_ascii_lowercase().as_str() {
        "forge" => Some(1),
        "fabric" => Some(4),
        "quilt" => Some(5),
        "neoforge" => Some(6),
        // Weave accepts Fabric and NeoForge files, so do not filter server-side.
        "weave" => None,
        _ => None,
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CfLogo {
    #[serde(default)]
    thumbnail_url: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CfAuthor {
    #[serde(default)]
    name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CfCategory {
    #[serde(default)]
    name: String,
}

#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
struct CfHash {
    #[serde(default)]
    value: String,
    #[serde(default)]
    algo: u32,
}

#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
struct CfDependency {
    #[serde(default)]
    mod_id: u64,
    #[serde(default)]
    relation_type: u32,
}

#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
struct CfFile {
    id: u64,
    #[serde(default)]
    mod_id: u64,
    #[serde(default)]
    display_name: String,
    #[serde(default)]
    file_name: String,
    #[serde(default)]
    release_type: u32,
    #[serde(default)]
    file_date: String,
    #[serde(default)]
    download_url: Option<String>,
    #[serde(default)]
    file_length: u64,
    #[serde(default)]
    hashes: Vec<CfHash>,
    #[serde(default)]
    game_versions: Vec<String>,
    #[serde(default)]
    mod_loader_type: u32,
    #[serde(default)]
    dependencies: Vec<CfDependency>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CfMod {
    id: u64,
    #[serde(default)]
    name: String,
    #[serde(default)]
    slug: String,
    #[serde(default)]
    summary: String,
    #[serde(default)]
    logo: Option<CfLogo>,
    #[serde(default)]
    download_count: f64,
    #[serde(default)]
    authors: Vec<CfAuthor>,
    #[serde(default)]
    categories: Vec<CfCategory>,
    #[serde(default)]
    latest_files: Vec<CfFile>,
}

#[derive(Deserialize)]
struct CfList<T> {
    data: Vec<T>,
    #[serde(default)]
    pagination: Option<CfPagination>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CfPagination {
    #[serde(default)]
    total_count: u64,
}

#[derive(Deserialize)]
struct CfEnvelope<T> {
    data: Option<T>,
}

async fn get<T: for<'de> Deserialize<'de>>(
    http: &reqwest::Client,
    key: &str,
    url: &str,
) -> Result<T, String> {
    let response = http
        .get(url)
        .header("x-api-key", key)
        .header("Accept", "application/json")
        .send()
        .await
        .map_err(|e| format!("CurseForge is unreachable: {e}"))?;
    let status = response.status();
    let text = response.text().await.unwrap_or_default();
    if status.as_u16() == 403 {
        return Err("CurseForge rejected the API key (403). Add your own key in Settings.".into());
    }
    if !status.is_success() {
        return Err(format!("CurseForge error {status}"));
    }
    serde_json::from_str(&text).map_err(|e| format!("CurseForge returned unexpected data: {e}"))
}

fn to_hit(hit: CfMod) -> ModHit {
    let loaderless_versions = hit
        .latest_files
        .iter()
        .flat_map(|file| file.game_versions.clone())
        .filter(|version| version.chars().next().map(|c| c.is_ascii_digit()) == Some(true))
        .collect::<Vec<_>>();
    ModHit {
        project_id: hit.id.to_string(),
        slug: hit.slug,
        title: hit.name,
        description: hit.summary,
        icon_url: hit.logo.map(|logo| logo.thumbnail_url).filter(|url| !url.is_empty()),
        downloads: hit.download_count as u64,
        author: hit.authors.first().map(|a| a.name.clone()).unwrap_or_default(),
        categories: hit.categories.into_iter().map(|c| c.name).collect(),
        versions: loaderless_versions,
    }
}

pub async fn search_kind(
    http: &reqwest::Client,
    key: &str,
    query: &str,
    loader: &str,
    minecraft: &str,
    offset: u64,
    limit: u64,
    kind: ContentKind,
) -> Result<crate::modrinth::SearchPage, String> {
    let mut url = format!(
        "{API}/mods/search?gameId={GAME_ID}&classId={}&sortField=2&sortOrder=desc&pageSize={limit}&index={offset}&excludeAdult=true",
        class_id(kind)
    );
    if !query.trim().is_empty() {
        url.push_str(&format!("&searchFilter={}", urlencode(query.trim())));
    }
    if !minecraft.is_empty() {
        url.push_str(&format!("&gameVersion={}", urlencode(minecraft)));
    }
    if kind == ContentKind::Mod {
        if let Some(loader) = loader_type(loader) {
            url.push_str(&format!("&modLoaderType={loader}"));
        }
    }
    let list: CfList<CfMod> = get(http, key, &url).await?;
    let total = list
        .pagination
        .as_ref()
        .map(|pagination| pagination.total_count)
        .unwrap_or(list.data.len() as u64 + offset);
    let hits = list.data.into_iter().map(to_hit).collect::<Vec<_>>();
    Ok(crate::modrinth::SearchPage {
        hits,
        total,
        offset,
        limit,
    })
}

pub async fn search(
    http: &reqwest::Client,
    key: &str,
    query: &str,
    loader: &str,
    minecraft: &str,
    offset: u64,
    limit: u64,
) -> Result<crate::modrinth::SearchPage, String> {
    search_kind(
        http,
        key,
        query,
        loader,
        minecraft,
        offset,
        limit,
        ContentKind::Mod,
    )
    .await
}

fn loader_from_type(kind: u32) -> Option<&'static str> {
    match kind {
        1 => Some("forge"),
        4 => Some("fabric"),
        5 => Some("quilt"),
        6 => Some("neoforge"),
        _ => None,
    }
}

/// The single-file endpoint does not send `modLoaderType`; older responses put
/// the loader in `gameVersions` instead ("NeoForge", "Fabric", ...).
fn loader_from_game_versions(versions: &[String]) -> Option<&'static str> {
    versions.iter().find_map(|version| match version.to_ascii_lowercase().as_str() {
        "fabric" => Some("fabric"),
        "neoforge" => Some("neoforge"),
        "forge" => Some("forge"),
        "quilt" => Some("quilt"),
        _ => None,
    })
}

fn to_version(file: CfFile, mod_id: u64, loader: &str) -> ModVersion {
    let weave = loader.eq_ignore_ascii_case("weave");
    let loader = if weave { "" } else { loader };
    let sha1 = file
        .hashes
        .iter()
        .find(|hash| hash.algo == 1)
        .map(|hash| hash.value.clone());
    let version_type = match file.release_type {
        1 => "release",
        2 => "beta",
        _ => "alpha",
    };
    let loaders = match loader_from_type(file.mod_loader_type)
        .or_else(|| loader_from_game_versions(&file.game_versions))
    {
        Some(name) => vec![name.to_string()],
        None if weave => vec!["fabric".to_string(), "neoforge".to_string()],
        None if !loader.is_empty() => vec![loader.to_string()],
        None => Vec::new(),
    };
    ModVersion {
        id: file.id.to_string(),
        project_id: mod_id.to_string(),
        name: if file.display_name.is_empty() {
            file.file_name.clone()
        } else {
            file.display_name.clone()
        },
        version_number: {
            let name = if file.display_name.is_empty() {
                file.file_name.clone()
            } else {
                file.display_name.clone()
            };
            name
        },
        version_type: version_type.into(),
        // A file returned by an unfiltered lookup still carries its real
        // loader, so a pinned file can be checked against the profile.
        loaders,
        game_versions: file
            .game_versions
            .iter()
            .filter(|version| version.chars().next().map(|c| c.is_ascii_digit()) == Some(true))
            .cloned()
            .collect(),
        date_published: file.file_date.clone(),
        file: file.download_url.clone().map(|url| ModFile {
            url,
            filename: file.file_name.clone(),
            size: file.file_length,
            sha1,
        }),
        dependencies: Vec::new(),
        required_projects: file
            .dependencies
            .iter()
            .filter(|dep| dep.relation_type == 3 && dep.mod_id != 0)
            .map(|dep| dep.mod_id.to_string())
            .collect(),
        required_versions: Vec::new(),
    }
}

/// Exact project lookup by its page slug. Free-text search (`searchFilter`) is
/// fuzzy and often misses well-known pages (ProjectE among them), while the
/// endpoint's `slug` filter matches the page slug exactly.
pub async fn project_by_slug(
    http: &reqwest::Client,
    key: &str,
    slug: &str,
) -> Result<Option<ModHit>, String> {
    let url = format!("{API}/mods/search?gameId={GAME_ID}&slug={}", urlencode(slug));
    let list: CfList<CfMod> = get(http, key, &url).await?;
    Ok(list
        .data
        .into_iter()
        .map(to_hit)
        .find(|hit| hit.slug.eq_ignore_ascii_case(slug)))
}

/// One file by id, regardless of the 50-file window of `files`. Used when an
/// assistant pins a build that is older than that window.
pub async fn file(
    http: &reqwest::Client,
    key: &str,
    project: &str,
    file_id: &str,
) -> Result<Option<ModVersion>, String> {
    let project_id: u64 = project
        .parse()
        .map_err(|_| format!("'{project}' is not a CurseForge project id"))?;
    let envelope: CfEnvelope<CfFile> = get(
        http,
        key,
        &format!("{API}/mods/{project_id}/files/{file_id}"),
    )
    .await?;
    Ok(envelope
        .data
        .map(|file| to_version(file, project_id, "")))
}

/// All files for a CurseForge project that match the loader and game version,
/// newest first.
pub async fn files_kind(
    http: &reqwest::Client,
    key: &str,
    project: &str,
    loader: &str,
    minecraft: &str,
    kind: ContentKind,
) -> Result<Vec<ModVersion>, String> {
    let project_id: u64 = project
        .parse()
        .map_err(|_| format!("'{project}' is not a CurseForge project id"))?;
    let mut url = format!("{API}/mods/{project_id}/files?pageSize=50&index=0");
    if !minecraft.is_empty() {
        url.push_str(&format!("&gameVersion={}", urlencode(minecraft)));
    }
    if kind == ContentKind::Mod {
        if let Some(loader) = loader_type(loader) {
            url.push_str(&format!("&modLoaderType={loader}"));
        }
    }
    let list: CfList<CfFile> = get(http, key, &url).await?;
    Ok(list
        .data
        .into_iter()
        .map(|file| to_version(file, project_id, if kind == ContentKind::Mod { loader } else { "" }))
        .collect())
}

pub async fn files(
    http: &reqwest::Client,
    key: &str,
    project: &str,
    loader: &str,
    minecraft: &str,
) -> Result<Vec<ModVersion>, String> {
    files_kind(http, key, project, loader, minecraft, ContentKind::Mod).await
}

/// The newest release for a project, used when Add should not open a picker.
pub async fn best_file_kind(
    http: &reqwest::Client,
    key: &str,
    project: &str,
    loader: &str,
    minecraft: &str,
    kind: ContentKind,
) -> Result<Option<ModVersion>, String> {
    let mut files = files_kind(http, key, project, loader, minecraft, kind).await?;
    files.sort_by(|a, b| b.date_published.cmp(&a.date_published));
    if let Some(release) = files.iter().find(|file| file.version_type == "release") {
        return Ok(Some(release.clone()));
    }
    Ok(files.into_iter().next())
}

pub async fn project(http: &reqwest::Client, key: &str, id: &str) -> Result<ModHit, String> {
    let envelope: CfEnvelope<CfMod> = get(http, key, &format!("{API}/mods/{id}")).await?;
    envelope
        .data
        .map(to_hit)
        .ok_or_else(|| format!("CurseForge project {id} not found"))
}

pub async fn check(http: &reqwest::Client, key: &str) -> Result<String, String> {
    let url = format!("{API}/mods/search?gameId={GAME_ID}&pageSize=1");
    let _: CfList<CfMod> = get(http, key, &url).await?;
    Ok(if key == PUBLIC_KEY {
        "Shared key works (rate limited when busy)".into()
    } else {
        "Your key works".into()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// CurseForge's API is camelCase. Without the rename every optional field
    /// (downloads, latestFiles, gameVersions, fileLength, downloadUrl) silently
    /// fell back to 0/empty, which made every mod look like it had no builds.
    #[test]
    fn a_curseforge_search_hit_reads_its_camel_case_fields() {
        let hit: CfMod = serde_json::from_str(
            r#"{
                "id": 238222,
                "name": "Just Enough Items",
                "slug": "jei",
                "summary": "View items and recipes",
                "downloadCount": 123456,
                "logo": { "thumbnailUrl": "https://example.invalid/jei.png" },
                "authors": [{ "name": "mezz" }],
                "categories": [{ "name": "Map and Information" }],
                "latestFiles": [{
                    "id": 42,
                    "modId": 238222,
                    "displayName": "JEI 19.0.0",
                    "fileName": "jei-1.21.1.jar",
                    "releaseType": 1,
                    "fileDate": "2025-01-01T00:00:00Z",
                    "downloadUrl": "https://example.invalid/jei.jar",
                    "fileLength": 1000,
                    "hashes": [{ "value": "abc", "algo": 1 }],
                    "gameVersions": ["1.21.1", "NeoForge"],
                    "dependencies": [{ "modId": 1, "relationType": 3 }]
                }]
            }"#,
        )
        .unwrap();
        let out = to_hit(hit);
        assert_eq!(out.downloads, 123456);
        assert_eq!(out.author, "mezz");
        assert_eq!(out.versions, vec!["1.21.1"]);
        let files: CfList<CfFile> = serde_json::from_str(
            r#"{ "data": [{
                "id": 42, "modId": 238222, "displayName": "JEI 19.0.0",
                "fileName": "jei-1.21.1.jar", "releaseType": 1,
                "fileDate": "2025-01-01T00:00:00Z",
                "downloadUrl": "https://example.invalid/jei.jar", "fileLength": 1000,
                "hashes": [{ "value": "abc", "algo": 1 }],
                "gameVersions": ["1.21.1"],
                "dependencies": [{ "modId": 1, "relationType": 3 }]
            }] }"#,
        )
        .unwrap();
        let version = to_version(files.data[0].clone(), 238222, "neoforge");
        assert_eq!(version.version_number, "JEI 19.0.0");
        assert_eq!(version.game_versions, vec!["1.21.1"]);
        assert_eq!(version.file.unwrap().filename, "jei-1.21.1.jar");
    }
}

fn urlencode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            b' ' => out.push_str("%20"),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// Pulls the slug out of a CurseForge page url, e.g.
/// https://www.curseforge.com/minecraft/mc-mods/projecte -> "projecte".
pub fn slug_from_url(url: &str) -> Option<String> {
    let trimmed = url.trim_end_matches('/');
    let last = trimmed.rsplit('/').next()?;
    if last.is_empty() || last.contains('.') {
        return None;
    }
    Some(last.to_string())

}

#[cfg(test)]
mod loader_tests {
    use super::*;

#[test]
    fn a_file_keeps_its_real_loader_even_when_looked_up_unfiltered() {
        let file: CfFile = serde_json::from_str(
            r#"{
                "id": 42, "modId": 238222, "displayName": "JEI 19.0.0",
                "fileName": "jei-1.21.1.jar", "releaseType": 1,
                "fileDate": "2025-01-01T00:00:00Z",
                "downloadUrl": "https://example.invalid/jei.jar", "fileLength": 1000,
                "hashes": [{ "value": "abc", "algo": 1 }],
                "gameVersions": ["1.21.1", "Fabric"],
                "modLoaderType": 4
            }"#,
        )
        .unwrap();
        let version = to_version(file, 238222, "");
        assert_eq!(version.loaders, vec!["fabric"]);
        assert_eq!(version.game_versions, vec!["1.21.1"]);

        // The single-file endpoint omits modLoaderType; the loader tag is the
        // only signal, and a pinned NeoForge file must not pass as Fabric.
        let untagged: CfFile = serde_json::from_str(
            r#"{
                "id": 43, "modId": 238222, "displayName": "JEI 19.76",
                "fileName": "jei-1.21.1-neoforge-19.76.jar", "releaseType": 1,
                "fileDate": "2025-01-01T00:00:00Z",
                "downloadUrl": "https://example.invalid/jei.jar", "fileLength": 1000,
                "gameVersions": ["1.21.1", "NeoForge", "Server"]
            }"#,
        )
        .unwrap();
        let untagged = to_version(untagged, 238222, "");
        assert_eq!(untagged.loaders, vec!["neoforge"]);
    }
}
