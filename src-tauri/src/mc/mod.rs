pub mod install;
pub mod launch;

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Official launcher metadata, reduced to what this launcher needs.
#[derive(Deserialize, Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct VersionJson {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub inherits_from: Option<String>,
    #[serde(default)]
    pub main_class: Option<String>,
    #[serde(default)]
    pub minecraft_arguments: Option<String>,
    #[serde(default)]
    pub arguments: Option<Arguments>,
    #[serde(default)]
    pub libraries: Vec<Library>,
    #[serde(default)]
    pub downloads: Option<Downloads>,
    #[serde(default)]
    pub asset_index: Option<AssetIndexRef>,
    #[serde(default)]
    pub assets: Option<String>,
    #[serde(default)]
    pub java_version: Option<JavaVersion>,
    #[serde(rename = "type", default)]
    pub version_type: Option<String>,
    #[serde(default)]
    pub logging: Option<Logging>,
}

#[derive(Deserialize, Serialize, Clone, Debug, Default)]
pub struct Logging {
    #[serde(default)]
    pub client: Option<LoggingClient>,
}

#[derive(Deserialize, Serialize, Clone, Debug, Default)]
pub struct LoggingClient {
    #[serde(default)]
    pub argument: String,
    #[serde(default)]
    pub file: Option<LoggingFile>,
    #[serde(default)]
    pub r#type: Option<String>,
}

#[derive(Deserialize, Serialize, Clone, Debug, Default)]
pub struct LoggingFile {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub sha1: Option<String>,
}

#[derive(Deserialize, Serialize, Clone, Debug, Default)]
pub struct Arguments {
    #[serde(default)]
    pub game: Vec<ArgValue>,
    #[serde(default)]
    pub jvm: Vec<ArgValue>,
}

#[derive(Deserialize, Serialize, Clone, Debug)]
#[serde(untagged)]
pub enum ArgValue {
    Plain(String),
    Conditional {
        #[serde(default)]
        rules: Vec<Rule>,
        value: StringOrVec,
    },
}

#[derive(Deserialize, Serialize, Clone, Debug)]
#[serde(untagged)]
pub enum StringOrVec {
    One(String),
    Many(Vec<String>),
}

#[derive(Deserialize, Serialize, Clone, Debug, Default)]
pub struct Library {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub downloads: Option<LibDownloads>,
    #[serde(default)]
    pub natives: HashMap<String, String>,
    #[serde(default)]
    pub rules: Vec<Rule>,
    #[serde(default)]
    pub extract: Option<Extract>,
    #[serde(default)]
    pub url: Option<String>,
}

#[derive(Deserialize, Serialize, Clone, Debug, Default)]
pub struct LibDownloads {
    #[serde(default)]
    pub artifact: Option<Artifact>,
    #[serde(default)]
    pub classifiers: HashMap<String, Artifact>,
}

#[derive(Deserialize, Serialize, Clone, Debug, Default)]
pub struct Artifact {
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub sha1: Option<String>,
    #[serde(default)]
    pub size: Option<u64>,
}

#[derive(Deserialize, Serialize, Clone, Debug, Default)]
pub struct Extract {
    #[serde(default)]
    pub exclude: Vec<String>,
}

#[derive(Deserialize, Serialize, Clone, Debug, Default)]
pub struct Downloads {
    #[serde(default)]
    pub client: Option<Artifact>,
    #[serde(default)]
    pub server: Option<Artifact>,
}

#[derive(Deserialize, Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct AssetIndexRef {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub sha1: Option<String>,
    #[serde(default)]
    pub size: Option<u64>,
    #[serde(default)]
    pub total_size: Option<u64>,
}

#[derive(Deserialize, Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct JavaVersion {
    #[serde(default)]
    pub component: String,
    #[serde(default)]
    pub major_version: u32,
}

#[derive(Deserialize, Serialize, Clone, Debug, Default)]
pub struct Rule {
    #[serde(default)]
    pub action: String,
    #[serde(default)]
    pub os: Option<OsRule>,
    #[serde(default)]
    pub features: Option<HashMap<String, bool>>,
}

#[derive(Deserialize, Serialize, Clone, Debug, Default)]
pub struct OsRule {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub arch: Option<String>,
    #[serde(default)]
    pub version: Option<String>,
}

fn os_name() -> &'static str {
    if cfg!(target_os = "windows") {
        "windows"
    } else if cfg!(target_os = "macos") {
        "osx"
    } else {
        "linux"
    }
}

fn os_arch() -> &'static str {
    if cfg!(target_arch = "x86_64") {
        "x86_64"
    } else if cfg!(target_arch = "aarch64") {
        "arm64"
    } else {
        "x86"
    }
}

fn rule_matches(rule: &Rule) -> bool {
    if let Some(os) = &rule.os {
        if let Some(name) = &os.name {
            if name != os_name() {
                return false;
            }
        }
        if let Some(arch) = &os.arch {
            // Mojang's metadata uses "x86" while rust reports "x86_64"/"i686".
            let ok = match arch.as_str() {
                "x86" => os_arch() == "x86" || os_arch() == "x86_64",
                other => other == os_arch(),
            };
            if !ok {
                return false;
            }
        }
    }
    if let Some(features) = &rule.features {
        // This launcher never enables demo mode, custom resolution or quick play.
        for expected in features.values() {
            if *expected {
                return false;
            }
        }
    }
    true
}

/// Mojang's allow/disallow semantics: start allowed, last matching rule wins.
pub fn allowed(rules: &[Rule]) -> bool {
    if rules.is_empty() {
        return true;
    }
    let mut result = false;
    for rule in rules {
        if rule_matches(rule) {
            result = rule.action == "allow";
        }
    }
    result
}

/// maven coordinate -> relative path, e.g. net.fabricmc:fabric-loader:0.16.9
pub fn maven_path(coords: &str) -> Option<String> {
    let mut parts = coords.split(':');
    let group = parts.next()?;
    let artifact = parts.next()?;
    let version = parts.next()?;
    let classifier = parts.next();
    let file = match classifier {
        Some(c) if !c.is_empty() => format!("{artifact}-{version}-{c}.jar"),
        _ => format!("{artifact}-{version}.jar"),
    };
    Some(format!(
        "{}/{}/{}/{}",
        group.replace('.', "/"),
        artifact,
        version,
        file
    ))
}

/// Resolve a library to (relative path, download url, sha1).
pub fn library_file(lib: &Library) -> Option<(String, String, Option<String>)> {
    if !allowed(&lib.rules) {
        return None;
    }
    if let Some(dl) = &lib.downloads {
        if let Some(art) = &dl.artifact {
            if !art.url.is_empty() {
                let path = art
                    .path
                    .clone()
                    .or_else(|| maven_path(&lib.name))
                    .unwrap_or_else(|| lib.name.replace(':', "-"));
                return Some((path, art.url.clone(), art.sha1.clone()));
            }
        }
    }
    // fabric / neoforge style: maven coordinate + base repository url
    let path = maven_path(&lib.name)?;
    let base = lib.url.as_ref()?;
    Some((path.clone(), format!("{}{}", base.trim_end_matches('/'), format!("/{path}")), None))
}

/// Native classifier jar for the current platform, if this is a legacy natives library.
pub fn native_library(lib: &Library) -> Option<(String, String, Option<String>)> {
    if !allowed(&lib.rules) {
        return None;
    }
    let key = lib.natives.get(os_name())?;
    let classifier = key.replace("${arch}", if cfg!(target_pointer_width = "32") { "32" } else { "64" });
    let dl = lib.downloads.as_ref()?;
    let art = dl.classifiers.get(&classifier)?;
    let path = art
        .path
        .clone()
        .or_else(|| maven_path(&lib.name))
        .unwrap_or_default();
    Some((path, art.url.clone(), art.sha1.clone()))
}

/// The classifier of a modern native library, e.g. `natives-linux` in
/// `org.lwjgl:lwjgl:3.4.3:natives-linux`. Current version JSONs no longer use
/// the legacy `natives` map; the native jars are ordinary library entries with
/// a platform classifier instead.
pub fn native_classifier(lib: &Library) -> Option<&str> {
    let mut parts = lib.name.split(':');
    let _group = parts.next()?;
    let _artifact = parts.next()?;
    let _version = parts.next()?;
    parts.next().filter(|classifier| classifier.starts_with("natives-"))
}

/// The jar that carries this library's native binaries. Legacy version JSONs
/// declare a `natives` map with separate classifier downloads; modern ones list
/// a `:natives-linux` entry whose normal artifact *is* the native jar. Both must
/// be downloaded and extracted, or `System.loadLibrary` cannot find LWJGL.
pub fn native_jar(lib: &Library) -> Option<(String, String, Option<String>)> {
    if !allowed(&lib.rules) {
        return None;
    }
    if let Some(job) = native_library(lib) {
        return Some(job);
    }
    native_classifier(lib)?;
    let artifact = lib.downloads.as_ref()?.artifact.as_ref()?;
    if artifact.url.is_empty() {
        return None;
    }
    let path = artifact
        .path
        .clone()
        .or_else(|| maven_path(&lib.name))?;
    Some((path, artifact.url.clone(), artifact.sha1.clone()))
}

pub fn uses_natives(lib: &Library) -> bool {
    !lib.natives.is_empty() || native_classifier(lib).is_some()
}

pub struct McPaths {
    pub root: PathBuf,
}

impl McPaths {
    pub fn new(data: &Path) -> Self {
        McPaths {
            root: data.join("shared"),
        }
    }
    pub fn assets(&self) -> PathBuf {
        self.root.join("assets")
    }
    pub fn asset_objects(&self) -> PathBuf {
        self.assets().join("objects")
    }
    pub fn asset_indexes(&self) -> PathBuf {
        self.assets().join("indexes")
    }
    pub fn libraries(&self) -> PathBuf {
        self.root.join("libraries")
    }
    pub fn versions(&self) -> PathBuf {
        self.root.join("versions")
    }
    pub fn version_dir(&self, id: &str) -> PathBuf {
        self.versions().join(id)
    }
    pub fn version_json_path(&self, id: &str) -> PathBuf {
        self.version_dir(id).join(format!("{id}.json"))
    }
}

/// The profile's own instance folder. It is named after the profile, with the
/// UUID only as a fallback for a store that has not been migrated yet.
pub fn instance_dir(data: &Path, profile: &crate::store::Profile) -> PathBuf {
    data.join("instances").join(if profile.folder.is_empty() {
        &profile.id
    } else {
        &profile.folder
    })
}

pub fn instance_dir_named(data: &Path, folder: &str) -> PathBuf {
    data.join("instances").join(folder)
}

pub fn read_version_json(paths: &McPaths, id: &str) -> Result<VersionJson, String> {
    let path = paths.version_json_path(id);
    let text = std::fs::read_to_string(&path)
        .map_err(|e| format!("version {} is not installed ({}): {e}", id, path.display()))?;
    serde_json::from_str(&text).map_err(|e| format!("invalid version json for {id}: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Minecraft 26.3 requires Java 25 and Mojang writes it as `majorVersion`.
    /// When that field did not map to `major_version` every version looked like
    /// it needed Java 0, so the launcher started 26.3 on whatever Java it found
    /// first (Java 21 here) instead of downloading 25.
    #[test]
    fn version_json_reads_the_camel_case_java_version() {
        let raw = r#"{
            "id": "26.3",
            "javaVersion": { "component": "java-runtime-epsilon", "majorVersion": 25 },
            "assetIndex": { "id": "34", "url": "https://example.invalid/34.json", "totalSize": 1234 }
        }"#;
        let version: VersionJson = serde_json::from_str(raw).unwrap();
        assert_eq!(version.java_version.as_ref().unwrap().major_version, 25);
        assert_eq!(
            version.java_version.as_ref().unwrap().component,
            "java-runtime-epsilon"
        );
        assert_eq!(version.asset_index.as_ref().unwrap().total_size, Some(1234));
    }

    /// Older versions can omit the field; 21 is the safe default there.
    #[test]
    fn version_json_without_java_version_stays_empty() {
        let version: VersionJson = serde_json::from_str(r#"{ "id": "1.12.2" }"#).unwrap();
        assert!(version.java_version.is_none());
    }

    /// 26.3 lists LWJGL's natives as a normal library with a `:natives-linux`
    /// classifier and no `natives` map. The launcher used to only look at the
    /// legacy map, so it extracted nothing and the game died with
    /// `Failed to locate library: liblwjgl.so`.
    #[test]
    fn modern_native_library_is_found_by_classifier() {
        let raw = r#"{
            "name": "org.lwjgl:lwjgl:3.4.3:natives-linux",
            "downloads": {
                "artifact": {
                    "path": "org/lwjgl/lwjgl/3.4.3/lwjgl-3.4.3-natives-linux.jar",
                    "url": "https://libraries.minecraft.net/org/lwjgl/lwjgl/3.4.3/lwjgl-3.4.3-natives-linux.jar",
                    "sha1": "2800e134537db1a175eba41c430b1018eddc48f0"
                }
            },
            "rules": [{ "action": "allow", "os": { "name": "linux" } }]
        }"#;
        let lib: Library = serde_json::from_str(raw).unwrap();
        assert_eq!(native_classifier(&lib), Some("natives-linux"));
        let (path, url, sha1) = native_jar(&lib).expect("native jar");
        assert!(path.ends_with("lwjgl-3.4.3-natives-linux.jar"));
        assert!(url.ends_with("lwjgl-3.4.3-natives-linux.jar"));
        assert_eq!(sha1.as_deref(), Some("2800e134537db1a175eba41c430b1018eddc48f0"));
    }

    /// The old packaging still has to work: a `natives` map with a classifier
    /// download, not a `:natives-*` library name.
    #[test]
    fn legacy_natives_map_is_found_too() {
        let raw = r#"{
            "name": "org.lwjgl.lwjgl:lwjgl:2.9.4",
            "natives": { "linux": "natives-linux" },
            "downloads": {
                "classifiers": {
                    "natives-linux": {
                        "path": "org/lwjgl/lwjgl/lwjgl/2.9.4/lwjgl-2.9.4-natives-linux.jar",
                        "url": "https://example.invalid/lwjgl-natives.jar",
                        "sha1": "abc"
                    }
                }
            }
        }"#;
        let lib: Library = serde_json::from_str(raw).unwrap();
        assert!(native_classifier(&lib).is_none());
        let (path, _, _) = native_jar(&lib).expect("legacy native jar");
        assert!(path.ends_with("lwjgl-2.9.4-natives-linux.jar"));
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct InstallProgress {
    pub profile_id: String,
    pub stage: String,
    pub message: String,
    pub current: u64,
    pub total: u64,
    pub done: bool,
    pub error: Option<String>,
}
