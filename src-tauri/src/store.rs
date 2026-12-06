use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct ProfileMod {
    pub id: String,
    pub name: String,
    /// modrinth | curseforge | local
    pub source: String,
    pub slug: Option<String>,
    pub version_id: Option<String>,
    pub file_name: Option<String>,
    pub enabled: bool,
    pub icon: Option<String>,
    /// direct download url for mods that came from an imported pack
    pub url: Option<String>,
    /// the human readable version number of the installed build, when known
    #[serde(default)]
    pub version: Option<String>,
    /// true when the mod came from the profile's preset (or a dependency of one)
    #[serde(default)]
    pub from_preset: bool,
}

impl Default for ProfileMod {
    fn default() -> Self {
        ProfileMod {
            id: String::new(),
            name: String::new(),
            source: "modrinth".into(),
            slug: None,
            version_id: None,
            file_name: None,
            enabled: true,
            icon: None,
            url: None,
            version: None,
            from_preset: false,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct Profile {
    pub id: String,
    /// On-disk folder under instances/. Derived from the profile name so the
    /// directory is recognisable, and kept stable across renames.
    #[serde(default)]
    pub folder: String,
    pub name: String,
    /// vanilla | fabric | neoforge
    pub loader: String,
    pub loader_version: Option<String>,
    pub minecraft: String,
    pub memory_mb: u32,
    pub jvm_args: String,
    pub game_dir: Option<String>,
    pub java_path: Option<String>,
    pub preset_id: Option<String>,
    pub icon: Option<String>,
    /// pinned profiles are shown first in the profiles grid
    #[serde(default)]
    pub pinned: bool,
    pub created: i64,
    pub last_played: Option<i64>,
    pub playtime_seconds: u64,
    pub mods: Vec<ProfileMod>,
    /// set while a game process from this launcher is running
    pub running: bool,
    pub installed: bool,
    /// Error count the owner chose to ignore. The launch warning is only shown
    /// when the current error count differs from this, so ignoring one set of
    /// problems does not silence a different one later.
    #[serde(default)]
    pub ignored_preflight_errors: u32,
    /// Sorted issue ids the owner ignored. A different set shows the warning
    /// again, even when it happens to contain the same number of errors.
    #[serde(default)]
    pub ignored_preflight_signature: String,
}

impl Default for Profile {
    fn default() -> Self {
        Profile {
            id: String::new(),
            folder: String::new(),
            name: String::new(),
            loader: "fabric".into(),
            loader_version: None,
            minecraft: "1.21.1".into(),
            memory_mb: 4096,
            jvm_args: String::new(),
            game_dir: None,
            java_path: None,
            preset_id: None,
            icon: None,
            pinned: false,
            created: 0,
            last_played: None,
            playtime_seconds: 0,
            mods: Vec::new(),
            running: false,
            installed: false,
            ignored_preflight_errors: 0,
            ignored_preflight_signature: String::new(),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct PresetMod {
    pub name: String,
    pub title: String,
    /// modrinth | curseforge | unresolved
    pub source: String,
    pub slug: Option<String>,
    pub version_id: Option<String>,
    pub url: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct Preset {
    pub id: String,
    pub family: Option<String>,
    pub name: String,
    pub loader: String,
    pub minecraft: String,
    pub description: Option<String>,
    pub mods: Vec<PresetMod>,
    pub is_latest_target: bool,
    /// seed | user | imported
    pub source: String,
    pub updated: i64,
}

impl Default for Preset {
    fn default() -> Self {
        Preset {
            id: String::new(),
            family: None,
            name: String::new(),
            loader: "fabric".into(),
            minecraft: "1.21.1".into(),
            description: None,
            mods: Vec::new(),
            is_latest_target: false,
            source: "user".into(),
            updated: 0,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Account {
    pub id: String,
    pub name: String,
    pub uuid: String,
    /// msa | offline
    pub kind: String,
    pub access_token: Option<String>,
    pub refresh_token: Option<String>,
    pub expires_at: Option<i64>,
    pub skin_url: Option<String>,
    pub xuid: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct PublicAccount {
    pub id: String,
    pub name: String,
    pub uuid: String,
    pub kind: String,
    pub skin_url: Option<String>,
    pub expired: bool,
}

impl From<&Account> for PublicAccount {
    fn from(a: &Account) -> Self {
        PublicAccount {
            id: a.id.clone(),
            name: a.name.clone(),
            uuid: a.uuid.clone(),
            kind: a.kind.clone(),
            skin_url: a.skin_url.clone(),
            expired: a.kind == "msa"
                && a.expires_at.map(|e| e < now_ms()).unwrap_or(false),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Server {
    pub id: String,
    pub name: String,
    pub address: String,
    pub profile_id: Option<String>,
    pub note: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Session {
    pub profile_id: String,
    pub started: i64,
    pub ended: i64,
    pub seconds: u64,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub memory_mb: u32,
    pub java_path: Option<String>,
    pub mcp_enabled: bool,
    pub mcp_port: u16,
    pub mcp_token: String,
    pub close_on_launch: bool,
    pub download_concurrency: u32,
    /// Optional CurseForge key; when empty the shared public key is used.
    #[serde(default)]
    pub curseforge_api_key: Option<String>,
    /// Shows advanced controls on preset mods (version picker, remove).
    #[serde(default)]
    pub developer_mode: bool,
    /// Launcher accent colour, `#RRGGBB`.
    #[serde(default = "default_accent")]
    pub accent_color: String,
    /// Discord Rich Presence. Existing stores default to on, as before.
    #[serde(default = "default_true")]
    pub discord_presence: bool,
}

fn default_accent() -> String {
    "#1FC7FF".into()
}

fn default_true() -> bool {
    true
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            memory_mb: 4096,
            java_path: None,
            mcp_enabled: false,
            mcp_port: 47821,
            mcp_token: uuid::Uuid::new_v4().simple().to_string()[..16].to_string(),
            close_on_launch: false,
            download_concurrency: 6,
            curseforge_api_key: None,
            developer_mode: false,
            accent_color: default_accent(),
            discord_presence: true,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Store {
    pub profiles: Vec<Profile>,
    pub presets: Vec<Preset>,
    pub accounts: Vec<Account>,
    pub active_profile: Option<String>,
    pub active_account: Option<String>,
    pub servers: Vec<Server>,
    pub sessions: Vec<Session>,
    pub settings: Settings,
    /// one-time cleanup of mods that were dropped from the shipped presets
    #[serde(default)]
    pub retired_preset_mods_removed: bool,
    /// Removes the fake Flashback NeoForge jar that crashed Mixin on launch.
    #[serde(default)]
    pub flashback_removed: bool,
    /// Last mod-list snapshots per profile, newest last (capped at 10).
    #[serde(default)]
    pub snapshots: Vec<ProfileSnapshot>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct ProfileSnapshot {
    pub id: String,
    pub profile_id: String,
    pub created: i64,
    /// what caused this snapshot, e.g. "Added Sodium"
    pub reason: String,
    pub mods: Vec<ProfileMod>,
}

/// Mods that were dropped from the shipped presets and must not keep loading
/// from an existing instance. Matched by slug first, then by display name (the
/// presets and older stores spell these names in lower case).
const RETIRED_PRESET_SLUGS: [&str; 3] = ["sodium-extra", "ebe", "ebe-reloaded"];
const RETIRED_PRESET_NAMES: [&str; 2] = ["Sodium Extra", "Enhanced Block Entities"];

fn is_flashback_mod(entry: &ProfileMod) -> bool {
    entry
        .slug
        .as_deref()
        .map(|slug| slug.to_ascii_lowercase().starts_with("flashback"))
        .unwrap_or(false)
        || entry.name.to_ascii_lowercase().contains("flashback")
}

/// Flashback has no NeoForge port. The old "flashback-neoforge-fixed" entry was
/// a Mixin pack for Sinytra Connector and crashes a vanilla NeoForge instance
/// with a ClassNotFoundException before the window opens. Drop it (and its jar)
/// from every existing NeoForge profile once; Fabric profiles keep Flashback.
fn remove_neoforge_flashback(profiles: &mut [Profile], dir: &Path) -> bool {
    let mut changed = false;
    for profile in profiles.iter_mut() {
        if profile.loader != "neoforge" || !profile.mods.iter().any(is_flashback_mod) {
            continue;
        }
        let doomed: Vec<ProfileMod> = profile
            .mods
            .iter()
            .filter(|entry| is_flashback_mod(entry))
            .cloned()
            .collect();
        profile.mods.retain(|entry| !is_flashback_mod(entry));
        let mods_dir = profile_instance_path(dir, profile).join("mods");
        for entry in doomed {
            if let Some(file) = entry.file_name.as_deref().filter(|file| !file.is_empty()) {
                let _ = fs::remove_file(mods_dir.join(file));
                let _ = fs::remove_file(mods_dir.join(format!("{file}.disabled")));
            }
        }
        changed = true;
    }
    changed
}

fn is_retired_preset_mod(entry: &ProfileMod) -> bool {
    entry
        .slug
        .as_deref()
        .map(|slug| {
            RETIRED_PRESET_SLUGS
                .iter()
                .any(|retired| slug.eq_ignore_ascii_case(retired))
        })
        .unwrap_or(false)
        || RETIRED_PRESET_NAMES
            .iter()
            .any(|name| entry.name.eq_ignore_ascii_case(name))
}

/// More Culling 1.9.2 declares Sodium <= 0.9.3-beta.1 incompatible, while the
/// 26.3 presets must stay on Sodium 0.9.2 (Iris 1.11.7 and Better Block Entities
/// 1.3.9 pin that exact build). 1.9.1 is the newest build that accepts it.
const MORE_CULLING_OLD_26_3: [&str; 2] = ["loquqFkT", "CrZ3fy5A"];
const MORE_CULLING_FABRIC_26_3: &str = "5jIORlSK";
const MORE_CULLING_NEOFORGE_26_3: &str = "mcJkKkUL";

fn profile_instance_path(dir: &Path, profile: &Profile) -> PathBuf {
    dir.join("instances").join(if profile.folder.is_empty() {
        &profile.id
    } else {
        &profile.folder
    })
}

fn is_more_culling(entry: &ProfileMod) -> bool {
    entry
        .slug
        .as_deref()
        .map(|slug| slug.eq_ignore_ascii_case("moreculling"))
        .unwrap_or(false)
        || entry.name.eq_ignore_ascii_case("More Culling")
}

/// Re-pins More Culling on existing 26.3 preset profiles. The old version's jar
/// is removed so the next launch downloads 1.9.1; otherwise the 1.9.2 jar would
/// keep loading next to it and Fabric would abort with the same conflict.
fn repin_more_culling(profiles: &mut [Profile], dir: &Path) -> bool {
    let mut changed = false;
    for profile in profiles.iter_mut() {
        let preset_backed =
            profile.preset_id.is_some() || profile.mods.iter().any(|entry| entry.from_preset);
        if !preset_backed || profile.minecraft != "26.3" {
            continue;
        }
        let pinned = if profile.loader == "neoforge" {
            MORE_CULLING_NEOFORGE_26_3
        } else {
            MORE_CULLING_FABRIC_26_3
        };
        let mut repinned = false;
        for entry in profile.mods.iter_mut().filter(|entry| is_more_culling(entry)) {
            let Some(old) = entry.version_id.as_deref() else {
                continue;
            };
            if !MORE_CULLING_OLD_26_3.contains(&old) {
                continue;
            }
            entry.version_id = Some(pinned.to_string());
            entry.file_name = None;
            entry.version = None;
            repinned = true;
        }
        if !repinned {
            continue;
        }
        let mods_dir = profile_instance_path(dir, profile).join("mods");
        if let Ok(files) = fs::read_dir(&mods_dir) {
            for file in files.flatten() {
                let name = file.file_name().to_string_lossy().to_string();
                if name.starts_with("moreculling-") {
                    let _ = fs::remove_file(file.path());
                }
            }
        }
        changed = true;
    }
    changed
}

/// One-time cleanup for profiles created before mods were dropped from the
/// shipped presets (Sodium Extra, Enhanced Block Entities — the latter conflicts
/// with Better Block Entities, which the presets keep). Removing the entry is not
/// enough: its jar would keep loading, so the file is deleted too. Profiles that
/// never used a preset are untouched, as is a copy the owner adds after the
/// migration has run once.
fn remove_retired_preset_mods(profiles: &mut [Profile], dir: &Path) -> bool {
    let mut changed = false;
    for profile in profiles.iter_mut() {
        let preset_backed =
            profile.preset_id.is_some() || profile.mods.iter().any(|entry| entry.from_preset);
        if !preset_backed || !profile.mods.iter().any(is_retired_preset_mod) {
            continue;
        }
        let doomed: Vec<ProfileMod> = profile
            .mods
            .iter()
            .filter(|entry| is_retired_preset_mod(entry))
            .cloned()
            .collect();
        profile.mods.retain(|entry| !is_retired_preset_mod(entry));
        let mods_dir = profile_instance_path(dir, profile).join("mods");
        for entry in doomed {
            if let Some(file) = entry.file_name.as_deref().filter(|file| !file.is_empty()) {
                let _ = fs::remove_file(mods_dir.join(file));
                let _ = fs::remove_file(mods_dir.join(format!("{file}.disabled")));
            }
        }
        changed = true;
    }
    changed
}

/// Makes a profile name safe to use as a directory while keeping it readable.
/// Slashes and control characters would escape the instances folder, so they
/// become dashes instead of being dropped silently.
fn folder_stem(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut last_dash = false;
    for character in name.trim().chars() {
        let keep = character.is_alphanumeric()
            || matches!(character, ' ' | '-' | '_' | '.' | '(' | ')' | '[' | ']');
        if keep {
            out.push(character);
            last_dash = false;
        } else if !last_dash {
            out.push('-');
            last_dash = true;
        }
        if out.chars().count() >= 64 {
            break;
        }
    }
    let trimmed = out.trim_matches(|c: char| c == '.' || c.is_whitespace() || c == '-');
    if trimmed.is_empty() {
        "Profile".into()
    } else {
        trimmed.to_string()
    }
}

fn folder_key(folder: &str) -> String {
    folder.to_lowercase()
}

/// A readable folder name, with the id's first eight characters only when two
/// profile names would otherwise share a directory.
pub fn unique_profile_folder(name: &str, id: &str, used: &HashSet<String>) -> String {
    let base = folder_stem(name);
    let short: String = id.chars().filter(|c| c.is_ascii_alphanumeric()).take(8).collect();
    let mut candidate = base.clone();
    if used.contains(&folder_key(&candidate)) {
        candidate = if short.is_empty() {
            format!("{base} 2")
        } else {
            format!("{base} ({short})")
        };
    }
    let mut suffix = 2;
    while used.contains(&folder_key(&candidate)) {
        candidate = format!("{base} ({short}-{suffix})");
        suffix += 1;
    }
    candidate
}

fn valid_folder(folder: &str) -> bool {
    !folder.is_empty()
        && !folder.contains(['/', '\\'])
        && folder != "."
        && folder != ".."
        && folder_stem(folder).eq(folder)
}

/// Existing profiles were stored under their UUID. Move those directories to a
/// readable name once, and persist a folder for every profile. Renames inside the
/// same instances directory are cheap even when worlds are large.
fn migrate_profile_folders(dir: &Path, profiles: &mut [Profile]) -> bool {
    let instances = dir.join("instances");
    let mut used: HashSet<String> = HashSet::new();
    let mut changed = false;

    // Preserve folders that are already assigned and valid before handing out
    // new names, so two old profiles cannot race for the same readable name.
    for profile in profiles.iter_mut() {
        let valid = valid_folder(&profile.folder);
        if valid && !used.contains(&folder_key(&profile.folder)) {
            used.insert(folder_key(&profile.folder));
            continue;
        }
        profile.folder.clear();
        changed = true;
    }

    for profile in profiles.iter_mut() {
        if !profile.folder.is_empty() {
            continue;
        }
        let mut folder = unique_profile_folder(&profile.name, &profile.id, &used);
        let old = instances.join(&profile.id);
        let mut target = instances.join(&folder);
        // A directory that is not owned by another profile may already use the
        // readable name (for example after a crash mid-migration).
        let mut assigned = true;
        if old.exists() {
            if target.exists() {
                let mut n = 2;
                loop {
                    folder = format!("{folder} ({n})");
                    target = instances.join(&folder);
                    if !target.exists() {
                        break;
                    }
                    n += 1;
                }
            }
            if fs::rename(&old, &target).is_err() {
                // Do not point the profile at a directory that does not contain
                // its old instance. Leaving the folder empty makes `instance_dir`
                // fall back to the UUID and lets the next load retry the rename.
                assigned = false;
            }
        }
        if assigned {
            used.insert(folder_key(&folder));
            profile.folder = folder;
        } else {
            profile.folder.clear();
        }
        changed = true;
    }
    changed
}

impl Store {
    /// Stores a snapshot of a profile's mod list and keeps only the newest ten.
    pub fn snapshot_profile(&mut self, profile_id: &str, reason: &str) {
        let Some(profile) = self.profile(profile_id) else {
            return;
        };
        self.snapshots.push(ProfileSnapshot {
            id: new_id(),
            profile_id: profile_id.to_string(),
            created: now(),
            reason: reason.to_string(),
            mods: profile.mods.clone(),
        });
        let total = self
            .snapshots
            .iter()
            .filter(|snapshot| snapshot.profile_id == profile_id)
            .count();
        let drop = total.saturating_sub(10);
        let mut seen = 0usize;
        self.snapshots.retain(|snapshot| {
            if snapshot.profile_id != profile_id {
                return true;
            }
            seen += 1;
            seen > drop
        });
    }

    pub fn snapshots_for(&self, profile_id: &str) -> Vec<ProfileSnapshot> {
        let mut list: Vec<ProfileSnapshot> = self
            .snapshots
            .iter()
            .filter(|snapshot| snapshot.profile_id == profile_id)
            .cloned()
            .collect();
        // we keep the newest last; the UI wants newest first
        list.reverse();
        list
    }

    pub fn load(dir: &Path) -> Store {
        let path = dir.join("launcher.json");
        let mut store = match fs::read_to_string(&path) {
            Ok(text) => match serde_json::from_str::<Store>(&text) {
                Ok(store) => store,
                Err(error) => {
                    // A store we cannot read must never be overwritten silently:
                    // keep a copy next to it so profiles and settings are recoverable.
                    let backup = dir.join(format!("launcher.json.corrupt-{}", now()));
                    match fs::copy(&path, &backup) {
                        Ok(_) => eprintln!(
                            "launcher.json is unreadable ({error}); kept a copy at {}",
                            backup.display()
                        ),
                        Err(copy_error) => eprintln!(
                            "launcher.json is unreadable ({error}) and could not be backed up: {copy_error}"
                        ),
                    }
                    Store::default()
                }
            },
            Err(_) => Store::default(),
        };
        let folders_changed = migrate_profile_folders(dir, &mut store.profiles);
        let mut changed = folders_changed;
        // Weave ships no default presets. Drop any left by an older install.
        let before = store.presets.len();
        store.presets.retain(|preset| preset.source != "seed");
        if store.presets.len() != before {
            changed = true;
        }
        if repin_more_culling(&mut store.profiles, dir) {
            changed = true;
        }
        if !store.retired_preset_mods_removed {
            remove_retired_preset_mods(&mut store.profiles, dir);
            store.retired_preset_mods_removed = true;
            changed = true;
        }
        if !store.flashback_removed {
            remove_neoforge_flashback(&mut store.profiles, dir);
            store.flashback_removed = true;
            changed = true;
        }
        if changed {
            let _ = store.save(dir);
        }
        if store.settings.mcp_token.is_empty() {
            store.settings.mcp_token = uuid::Uuid::new_v4().simple().to_string()[..16].to_string();
        }
        store
    }

    pub fn save(&self, dir: &Path) -> std::io::Result<()> {
        fs::create_dir_all(dir)?;
        let path = dir.join("launcher.json");
        let tmp = dir.join("launcher.json.tmp");
        let text = serde_json::to_string_pretty(self).unwrap_or_else(|_| "{}".into());
        fs::write(&tmp, text)?;
        fs::rename(tmp, path)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(dir.join("launcher.json"), fs::Permissions::from_mode(0o600));
        }
        Ok(())
    }

    pub fn profile(&self, id: &str) -> Option<&Profile> {
        self.profiles.iter().find(|p| p.id == id)
    }

    pub fn profile_mut(&mut self, id: &str) -> Option<&mut Profile> {
        self.profiles.iter_mut().find(|p| p.id == id)
    }

    pub fn account(&self, id: &str) -> Option<&Account> {
        self.accounts.iter().find(|a| a.id == id)
    }

    pub fn active_account(&self) -> Option<&Account> {
        self.active_account
            .as_ref()
            .and_then(|id| self.accounts.iter().find(|a| &a.id == id))
            .or_else(|| self.accounts.first())
    }

    pub fn preset(&self, id: &str) -> Option<&Preset> {
        self.presets.iter().find(|p| p.id == id)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Bootstrap {
    pub profiles: Vec<Profile>,
    pub presets: Vec<Preset>,
    pub accounts: Vec<PublicAccount>,
    pub active_profile: Option<String>,
    pub active_account: Option<String>,
    pub servers: Vec<Server>,
    pub sessions: Vec<Session>,
    pub settings: Settings,
    pub data_dir: String,
}

impl Bootstrap {
    pub fn from_store(store: &Store, dir: &Path) -> Bootstrap {
        Bootstrap {
            profiles: store.profiles.clone(),
            presets: store.presets.clone(),
            accounts: store.accounts.iter().map(PublicAccount::from).collect(),
            active_profile: store.active_profile.clone(),
            active_account: store.active_account().map(|a| a.id.clone()),
            servers: store.servers.clone(),
            sessions: store.sessions.clone(),
            settings: store.settings.clone(),
            data_dir: dir.display().to_string(),
        }
    }
}

pub fn data_dir() -> PathBuf {
    if let Ok(custom) = std::env::var("WEAVE_LAUNCHER_DATA") {
        return PathBuf::from(custom);
    }
    let base = dirs::data_dir().unwrap_or_else(|| PathBuf::from("."));
    base.join("weave-launcher")
}

pub fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

pub fn now() -> i64 {
    now_ms()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn preset_entry(id: &str, name: &str, slug: Option<&str>, file: &str) -> ProfileMod {
        ProfileMod {
            id: id.into(),
            name: name.into(),
            source: "modrinth".into(),
            slug: slug.map(|value| value.to_string()),
            file_name: Some(file.into()),
            from_preset: true,
            ..ProfileMod::default()
        }
    }

    #[test]
    fn retired_preset_mods_are_removed_with_their_jars() {
        let dir = std::env::temp_dir().join(format!(
            "weave-store-test-{}",
            uuid::Uuid::new_v4().simple()
        ));
        let mods_dir = dir.join("instances").join("p1").join("mods");
        std::fs::create_dir_all(&mods_dir).unwrap();
        let retired_jars = [
            "sodium-extra-0.6.jar",
            "ebe-0.10.jar",
            "ebe-reloaded-0.1.jar",
            "ebe-legacy.jar",
        ];
        for file in retired_jars {
            std::fs::write(mods_dir.join(file), b"jar").unwrap();
        }
        let mut profiles = vec![
            Profile {
                id: "p1".into(),
                preset_id: Some("weave-essentials-fabric-26-3".into()),
                mods: vec![
                    preset_entry(
                        "se",
                        "Sodium Extra",
                        Some("sodium-extra"),
                        "sodium-extra-0.6.jar",
                    ),
                    preset_entry(
                        "eb",
                        "enhanced block entities",
                        Some("ebe"),
                        "ebe-0.10.jar",
                    ),
                    preset_entry(
                        "er",
                        "enhanced block entities",
                        Some("ebe-reloaded"),
                        "ebe-reloaded-0.1.jar",
                    ),
                    // A name-only entry (no slug) is retired too.
                    preset_entry(
                        "en",
                        "Enhanced Block Entities",
                        None,
                        "ebe-legacy.jar",
                    ),
                    ProfileMod {
                        id: "s".into(),
                        name: "Sodium".into(),
                        slug: Some("sodium".into()),
                        ..ProfileMod::default()
                    },
                    ProfileMod {
                        id: "bbe".into(),
                        name: "Better Block Entities".into(),
                        slug: Some("better-block-entities".into()),
                        ..ProfileMod::default()
                    },
                ],
                ..Profile::default()
            },
            Profile {
                id: "manual".into(),
                mods: vec![ProfileMod {
                    from_preset: false,
                    ..preset_entry(
                        "m",
                        "Sodium Extra",
                        Some("sodium-extra"),
                        "manual-sodium-extra.jar",
                    )
                }],
                ..Profile::default()
            },
        ];
        assert!(remove_retired_preset_mods(&mut profiles, &dir));
        assert_eq!(profiles[0].mods.len(), 2);
        assert!(profiles[0].mods.iter().any(|m| m.name == "Sodium"));
        assert!(profiles[0]
            .mods
            .iter()
            .any(|m| m.slug.as_deref() == Some("better-block-entities")));
        for file in retired_jars {
            assert!(!mods_dir.join(file).exists(), "{file} should be deleted");
        }
        // A profile that never used a preset keeps its own copy.
        assert_eq!(profiles[1].mods.len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_store_from_before_the_retired_cleanup_reruns_it() {
        // Older builds saved `sodiumExtraRemoved`; serde drops the unknown field,
        // so the new flag stays false and the cleanup runs once more.
        let old: Store = serde_json::from_str(
            r#"{"profiles":[{"id":"p","presetId":"x","mods":[{"slug":"ebe","fileName":"ebe.jar","fromPreset":true}]}],"sodiumExtraRemoved":true}"#,
        )
        .unwrap();
        assert!(!old.retired_preset_mods_removed);
        assert_eq!(old.profiles.len(), 1);
        assert_eq!(old.profiles[0].mods.len(), 1);
    }

    #[test]
    fn profile_folders_are_readable_and_never_shared() {
        let dir = std::env::temp_dir().join(format!(
            "weave-folder-test-{}",
            uuid::Uuid::new_v4().simple()
        ));
        let old = dir.join("instances").join("aaaaaaaa-1111-2222-3333-444444444444");
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join("marker.txt"), b"world").unwrap();
        let mut profiles = vec![
            Profile {
                id: "aaaaaaaa-1111-2222-3333-444444444444".into(),
                name: "My Pack".into(),
                ..Profile::default()
            },
            Profile {
                id: "bbbbbbbb-1111-2222-3333-444444444444".into(),
                name: "My Pack".into(),
                ..Profile::default()
            },
            Profile {
                id: "cccccccc-1111-2222-3333-444444444444".into(),
                name: "../unsafe/name".into(),
                ..Profile::default()
            },
        ];
        assert!(migrate_profile_folders(&dir, &mut profiles));
        assert_eq!(profiles[0].folder, "My Pack");
        assert!(dir.join("instances/My Pack/marker.txt").exists());
        assert!(profiles[1].folder.starts_with("My Pack ("));
        assert_ne!(profiles[0].folder, profiles[1].folder);
        assert!(!profiles[2].folder.contains('/'));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_the_last_ten_snapshots_per_profile_are_kept() {
        let mut store = Store::default();
        store.profiles.push(Profile {
            id: "p".into(),
            name: "Pack".into(),
            ..Profile::default()
        });
        for index in 0..12 {
            store.snapshot_profile("p", &format!("change {index}"));
        }
        assert_eq!(store.snapshots_for("p").len(), 10);
        assert_eq!(store.snapshots_for("p")[0].reason, "change 11");
        assert_eq!(store.snapshots_for("p")[9].reason, "change 2");
    }

    /// More Culling 1.9.2 cannot run with the Sodium 0.9.2 that Iris/BBE pin on
    /// 26.3, so existing profiles are moved to 1.9.1 and the old jar is deleted.
    #[test]
    fn more_culling_is_repinned_on_existing_26_3_profiles() {
        let dir = std::env::temp_dir().join(format!(
            "weave-moreculling-test-{}",
            uuid::Uuid::new_v4().simple()
        ));
        let mods_dir = dir.join("instances").join("fabric").join("mods");
        std::fs::create_dir_all(&mods_dir).unwrap();
        let old_jar = "moreculling-fabric-26.3-1.9.2.jar";
        std::fs::write(mods_dir.join(old_jar), b"jar").unwrap();

        let more_culling = |version: &str, file: Option<&str>, preset: bool| ProfileMod {
            id: "mc".into(),
            name: "More Culling".into(),
            source: "modrinth".into(),
            slug: Some("moreculling".into()),
            version_id: Some(version.into()),
            file_name: file.map(|file| file.into()),
            from_preset: preset,
            ..ProfileMod::default()
        };
        let mut profiles = vec![
            Profile {
                id: "fabric".into(),
                loader: "fabric".into(),
                minecraft: "26.3".into(),
                preset_id: Some("weave-essentials-fabric-26-3".into()),
                mods: vec![
                    more_culling("loquqFkT", Some(old_jar), true),
                    more_culling("loquqFkT", None, true),
                ],
                ..Profile::default()
            },
            Profile {
                id: "neoforge".into(),
                loader: "neoforge".into(),
                minecraft: "26.3".into(),
                preset_id: Some("weave-essentials-neoforge-26-3".into()),
                mods: vec![more_culling("CrZ3fy5A", None, true)],
                ..Profile::default()
            },
            Profile {
                id: "old".into(),
                loader: "fabric".into(),
                minecraft: "1.21.1".into(),
                preset_id: Some("weave-essentials-fabric-1-21-1".into()),
                mods: vec![more_culling("zze1l7gB", None, true)],
                ..Profile::default()
            },
            Profile {
                id: "manual".into(),
                loader: "fabric".into(),
                minecraft: "26.3".into(),
                mods: vec![more_culling("loquqFkT", None, false)],
                ..Profile::default()
            },
        ];

        assert!(repin_more_culling(&mut profiles, &dir));
        assert_eq!(
            profiles[0].mods[0].version_id.as_deref(),
            Some(MORE_CULLING_FABRIC_26_3)
        );
        assert!(profiles[0].mods[0].file_name.is_none());
        // A duplicated legacy entry is repinned too, so it cannot download 1.9.2 again.
        assert_eq!(
            profiles[0].mods[1].version_id.as_deref(),
            Some(MORE_CULLING_FABRIC_26_3)
        );
        assert!(!mods_dir.join(old_jar).exists());
        assert_eq!(
            profiles[1].mods[0].version_id.as_deref(),
            Some(MORE_CULLING_NEOFORGE_26_3)
        );
        // 1.21.1's More Culling 1.0.11 is fine with Sodium 0.8.13.
        assert_eq!(profiles[2].mods[0].version_id.as_deref(), Some("zze1l7gB"));
        // A hand-added copy on a manually built profile belongs to the owner.
        assert_eq!(profiles[3].mods[0].version_id.as_deref(), Some("loquqFkT"));
        let _ = std::fs::remove_dir_all(&dir);
    }

}
