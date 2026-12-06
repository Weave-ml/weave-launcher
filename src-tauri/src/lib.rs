mod antimalware;
mod bridge;
mod auth;
mod curseforge;
mod discord;
mod mc;
mod mcp;
mod modmeta;
mod modrinth;
mod packs;
mod ping;
mod store;

use mc::install::{self, Manifest};
use mc::launch;
use mc::InstallProgress;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use store::*;
use tauri::{AppHandle, Emitter, Manager, State};

/// One game launch made since this launcher window opened. The Instances window
/// lists these (running, closed or crashed) and can stream each one's log.
#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
struct SessionInstance {
    run_id: String,
    profile_id: String,
    pid: u32,
    name: String,
    loader: String,
    minecraft: String,
    started: i64,
    ended: Option<i64>,
    code: Option<i32>,
    stopped: bool,
    running: bool,
    log_file: Option<String>,
}

pub struct AppState {
    dir: PathBuf,
    store: Arc<Mutex<Store>>,
    http: reqwest::Client,
    manifest: Mutex<Option<(i64, Manifest)>>,
    mcp: Mutex<Option<mcp::McpHandle>>,
    running: Mutex<HashMap<String, u32>>,
    /// game launches in this session, newest last
    session: Mutex<Vec<SessionInstance>>,
    /// profile -> pid whose Stop button was pressed, so that exit is not a crash
    stopping: Mutex<HashMap<String, u32>>,
    discord: Mutex<discord::Discord>,
}

fn lock_store<'a>(state: &'a AppState) -> Result<std::sync::MutexGuard<'a, Store>, String> {
    state
        .store
        .lock()
        .map_err(|_| "state lock poisoned".to_string())
}

fn save_store(state: &AppState, store: &Store) -> Result<(), String> {
    store
        .save(&state.dir)
        .map_err(|e| format!("cannot save launcher state: {e}"))
}

async fn get_manifest(state: &AppState) -> Result<Manifest, String> {
    if let Ok(guard) = state.manifest.lock() {
        if let Some((fetched, manifest)) = guard.as_ref() {
            if now() - fetched < 10 * 60 * 1000 {
                return Ok(manifest.clone());
            }
        }
    }
    let manifest = install::fetch_manifest(&state.http).await?;
    if let Ok(mut guard) = state.manifest.lock() {
        *guard = Some((now(), manifest.clone()));
    }
    Ok(manifest)
}

fn loader_label(loader: &str) -> &'static str {
    match loader {
        "fabric" => "Fabric",
        "neoforge" => "NeoForge",
        "weave" => "Weave",
        "vanilla" => "Vanilla",
        _ => "Modded",
    }
}

/// Line 3 of the Discord card: what the profile actually is.
fn presence_context(profile: &Profile) -> String {
    let version = format!("{} {}", loader_label(&profile.loader), profile.minecraft);
    let mods = profile.mods.iter().filter(|entry| entry.enabled).count();
    if mods > 0 {
        format!("{version} · {mods} mods")
    } else {
        version
    }
}

fn emit_progress(
    app: &AppHandle,
    profile_id: &str,
    message: &str,
    done: bool,
    error: Option<String>,
) {
    let _ = app.emit(
        "install-progress",
        InstallProgress {
            profile_id: profile_id.to_string(),
            stage: if done {
                "done".into()
            } else {
                "install".into()
            },
            message: message.to_string(),
            current: 0,
            total: 0,
            done,
            error,
        },
    );
}

#[tauri::command]
fn bootstrap(state: State<'_, AppState>) -> Result<Bootstrap, String> {
    // The live process map is the truth. This both clears a stale `running` flag
    // left on disk by a previous launcher session and keeps the flag true while
    // the game is actually running: resetting every profile on every refresh hid
    // the Stop button (and could leave a crashed profile marked as running).
    let mut store = lock_store(&state)?;
    // Read after the store lock: launch_profile inserts the pid before it saves
    // running=true. Reading first would let this bootstrap overwrite that fresh
    // flag with false and hide Stop again.
    let live: HashSet<String> = state
        .running
        .lock()
        .map(|running| running.keys().cloned().collect())
        .unwrap_or_default();
    let mut changed = false;
    for profile in store.profiles.iter_mut() {
        let running = live.contains(&profile.id);
        if profile.running != running {
            profile.running = running;
            changed = true;
        }
    }
    if changed {
        let _ = save_store(&state, &store);
    }
    let data = Bootstrap::from_store(&store, &state.dir);
    drop(store);
    Ok(data)
}

#[tauri::command]
fn save_profile(state: State<'_, AppState>, profile: Profile) -> Result<Profile, String> {
    let mut store = lock_store(&state)?;
    let mut profile = profile;
    check_weave_target(&profile.loader, &profile.minecraft)?;
    let existing = store.profiles.iter().position(|item| item.id == profile.id);
    if let Some(index) = existing {
        let old = store.profiles[index].clone();
        // Changing the target while the profile is backed by a preset would
        // leave that preset's mods on an incompatible loader/version.
        if profile.loader != old.loader || profile.minecraft != old.minecraft {
            if let Some(preset) = old.preset_id.as_deref().and_then(|id| store.preset(id)) {
                if preset.loader != profile.loader || preset.minecraft != profile.minecraft {
                    return Err(format!(
                        "this profile uses the '{}' preset ({} {}). Apply a matching preset before changing its loader or version.",
                        preset.name, preset.loader, preset.minecraft
                    ));
                }
            }
        }
        profile.created = old.created;
        profile.playtime_seconds = old.playtime_seconds;
        profile.last_played = old.last_played;
        // Ignore state is written by its own command, not by the settings form.
        // Preserve it so saving a name cannot resurrect a dismissed warning.
        profile.ignored_preflight_errors = old.ignored_preflight_errors;
        profile.ignored_preflight_signature = old.ignored_preflight_signature.clone();
        // The frontend may echo the folder back; it is owned by the backend so
        // a profile can never point two instances at the same directory.
        profile.folder = old.folder.clone();
        let used: HashSet<String> = store
            .profiles
            .iter()
            .enumerate()
            .filter(|(item_index, _)| *item_index != index)
            .map(|(_, item)| item.folder.to_lowercase())
            .filter(|folder| !folder.is_empty())
            .collect();
        if profile.folder.is_empty() {
            profile.folder = unique_profile_folder(&profile.name, &profile.id, &used);
        }
        if profile.name != old.name && !old.running {
            let folder = unique_profile_folder(&profile.name, &profile.id, &used);
            if folder != old.folder && !folder.is_empty() {
                let from = mc::instance_dir_named(
                    &state.dir,
                    if old.folder.is_empty() {
                        &old.id
                    } else {
                        &old.folder
                    },
                );
                let to = mc::instance_dir_named(&state.dir, &folder);
                if !to.exists() {
                    if from.exists() {
                        std::fs::rename(&from, &to)
                            .map_err(|e| format!("cannot rename the instance folder: {e}"))?;
                    }
                    // A profile that has never launched has no directory yet;
                    // without this the first launch would create the old name.
                    profile.folder = folder;
                }
            }
        }
        store.profiles[index] = profile.clone();
    } else {
        if profile.id.is_empty() {
            profile.id = new_id();
        }
        let used: HashSet<String> = store
            .profiles
            .iter()
            .map(|item| item.folder.to_lowercase())
            .filter(|folder| !folder.is_empty())
            .collect();
        profile.folder = unique_profile_folder(&profile.name, &profile.id, &used);
        profile.created = now();
        store.profiles.push(profile.clone());
        if store.active_profile.is_none() {
            store.active_profile = Some(profile.id.clone());
        }
    }
    save_store(&state, &store)?;
    Ok(profile)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CreateProfileArgs {
    name: String,
    loader: Option<String>,
    minecraft: Option<String>,
    preset_id: Option<String>,
    memory_mb: Option<u32>,
}

/// Refuses explicit loader/version overrides that contradict a preset's target.
/// The MCP server and the New Profile flow both use this so a preset can never
/// be combined with a loader or Minecraft version it was not pinned for.
/// Weave's Fabric runtime currently targets one game version; refuse to build a
/// profile that would silently launch as plain NeoForge on another version.
fn check_weave_target(loader: &str, minecraft: &str) -> Result<(), String> {
    if loader == "weave" && minecraft != "1.21.1" {
        return Err(format!(
            "Weave currently supports Minecraft 1.21.1 only (got {minecraft})"
        ));
    }
    Ok(())
}

pub(crate) fn check_preset_target(
    preset: &Preset,
    loader: Option<&str>,
    minecraft: Option<&str>,
) -> Result<(), String> {
    let loader_mismatch = loader.is_some_and(|loader| !loader.eq_ignore_ascii_case(&preset.loader));
    let version_mismatch = minecraft.is_some_and(|minecraft| minecraft != preset.minecraft);
    if loader_mismatch || version_mismatch {
        return Err(format!(
            "the '{}' preset is for {} {} — omit the loader/version overrides or choose a matching preset",
            preset.name, preset.loader, preset.minecraft
        ));
    }
    Ok(())
}

#[tauri::command]
fn create_profile(state: State<'_, AppState>, args: CreateProfileArgs) -> Result<Profile, String> {
    let mut store = lock_store(&state)?;
    let preset = args
        .preset_id
        .as_ref()
        .and_then(|id| store.preset(id).cloned());
    if args.preset_id.is_some() && preset.is_none() {
        return Err("preset not found".into());
    }
    // A preset carries a target and a mod set. An explicit conflicting loader
    // or version used to produce a profile whose mods the loader cannot run.
    if let Some(preset) = preset.as_ref() {
        check_preset_target(preset, args.loader.as_deref(), args.minecraft.as_deref())?;
    }
    let loader = args
        .loader
        .clone()
        .or_else(|| preset.as_ref().map(|p| p.loader.clone()))
        .unwrap_or_else(|| "fabric".into());
    let minecraft = args
        .minecraft
        .clone()
        .or_else(|| preset.as_ref().map(|p| p.minecraft.clone()))
                    .unwrap_or_else(|| "1.21.1".into());
    check_weave_target(&loader, &minecraft)?;
    let profile_name = if args.name.trim().is_empty() {
        "New profile".to_string()
    } else {
        args.name
    };
    let id = new_id();
    let used: HashSet<String> = store
        .profiles
        .iter()
        .map(|item| item.folder.to_lowercase())
        .filter(|folder| !folder.is_empty())
        .collect();
    let profile = Profile {
        id: id.clone(),
        folder: unique_profile_folder(&profile_name, &id, &used),
        name: profile_name,
        loader,
        loader_version: None,
        minecraft,
        memory_mb: args.memory_mb.unwrap_or(store.settings.memory_mb),
        jvm_args: String::new(),
        game_dir: None,
        java_path: None,
        preset_id: preset.as_ref().map(|p| p.id.clone()),
        icon: None,
        pinned: false,
        created: now(),
        last_played: None,
        playtime_seconds: 0,
        mods: preset
            .as_ref()
            .map(modrinth::preset_to_mods)
            .unwrap_or_default(),
        running: false,
        installed: false,
        ignored_preflight_errors: 0,
        ignored_preflight_signature: String::new(),
    };
    store.profiles.push(profile.clone());
    if store.active_profile.is_none() {
        store.active_profile = Some(profile.id.clone());
    }
    save_store(&state, &store)?;
    Ok(profile)
}

#[tauri::command]
fn delete_profile(state: State<'_, AppState>, id: String) -> Result<(), String> {
    let mut store = lock_store(&state)?;
    let folder = store.profile(&id).cloned();
    store.profiles.retain(|p| p.id != id);
    if store.active_profile.as_deref() == Some(&id) {
        store.active_profile = store.profiles.first().map(|p| p.id.clone());
    }
    save_store(&state, &store)?;
    if let Some(profile) = folder {
        let _ = std::fs::remove_dir_all(mc::instance_dir(&state.dir, &profile));
    }
    Ok(())
}

#[tauri::command]
fn set_active_profile(state: State<'_, AppState>, id: Option<String>) -> Result<(), String> {
    let mut store = lock_store(&state)?;
    store.active_profile = id;
    save_store(&state, &store)
}

#[tauri::command]
fn set_active_account(state: State<'_, AppState>, id: Option<String>) -> Result<(), String> {
    let mut store = lock_store(&state)?;
    store.active_account = id;
    save_store(&state, &store)
}

#[tauri::command]
fn save_preset(state: State<'_, AppState>, preset: Preset) -> Result<Preset, String> {
    let mut store = lock_store(&state)?;
    let mut preset = preset;
    preset.updated = now();
    if let Some(existing) = store.presets.iter_mut().find(|p| p.id == preset.id) {
        if existing.source == "seed" {
            return Err(
                "Built-in presets can't be edited. Use \"Duplicate\" to make your own copy.".into(),
            );
        }
        if preset.family.is_none() {
            preset.family = existing.family.clone();
        }
        *existing = preset.clone();
    } else {
        if preset.id.is_empty() {
            preset.id = new_id();
        }
        if preset.source.is_empty() {
            preset.source = "user".into();
        }
        store.presets.push(preset.clone());
    }
    save_store(&state, &store)?;
    Ok(preset)
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
fn add_preset_mod(
    state: State<'_, AppState>,
    preset_id: String,
    source: String,
    name: String,
    title: String,
    slug: Option<String>,
    version_id: Option<String>,
    url: Option<String>,
    description: Option<String>,
) -> Result<Preset, String> {
    let mut store = lock_store(&state)?;
    let preset = store
        .presets
        .iter()
        .find(|p| p.id == preset_id)
        .ok_or("preset not found")?;
    if preset.source == "seed" {
        return Err("Built-in presets can't be edited. Use \"Duplicate\" first.".into());
    }
    if name.trim().is_empty() {
        return Err("mod name is missing".into());
    }
    let entry = PresetMod {
        name: name.trim().to_string(),
        title: if title.trim().is_empty() {
            name.clone()
        } else {
            title.trim().to_string()
        },
        source,
        slug,
        version_id,
        url,
        description,
    };
    let preset = store
        .presets
        .iter_mut()
        .find(|p| p.id == preset_id)
        .expect("preset checked above");
    // Adding the same project twice would install two jars for one mod, so a
    // pinned version replaces the previous entry instead.
    if let Some(index) = preset.mods.iter().position(|m| {
        m.source == entry.source
            && (m.name.eq_ignore_ascii_case(&entry.name)
                || m.title.eq_ignore_ascii_case(&entry.title))
    }) {
        preset.mods[index] = entry;
    } else {
        preset.mods.push(entry);
    }
    preset.updated = now();
    let result = preset.clone();
    save_store(&state, &store)?;
    Ok(result)
}

#[tauri::command]
fn remove_preset_mod(
    state: State<'_, AppState>,
    preset_id: String,
    name: String,
) -> Result<Preset, String> {
    let mut store = lock_store(&state)?;
    let preset = store
        .presets
        .iter()
        .find(|p| p.id == preset_id)
        .ok_or("preset not found")?;
    if preset.source == "seed" {
        return Err("Built-in presets can't be edited. Use \"Duplicate\" first.".into());
    }
    let preset = store
        .presets
        .iter_mut()
        .find(|p| p.id == preset_id)
        .expect("preset checked above");
    preset.mods.retain(|m| !m.name.eq_ignore_ascii_case(&name));
    preset.updated = now();
    let result = preset.clone();
    save_store(&state, &store)?;
    Ok(result)
}

#[tauri::command]
fn delete_preset(state: State<'_, AppState>, id: String) -> Result<(), String> {
    let mut store = lock_store(&state)?;
    if store
        .presets
        .iter()
        .any(|p| p.id == id && p.source == "seed")
    {
        return Err("Built-in presets can't be deleted.".into());
    }
    store.presets.retain(|p| p.id != id);
    save_store(&state, &store)
}

#[tauri::command]
fn preset_diff(
    state: State<'_, AppState>,
    a: String,
    b: String,
) -> Result<Vec<modrinth::PresetDiffEntry>, String> {
    let store = lock_store(&state)?;
    let preset_a = store.preset(&a).cloned().ok_or("preset not found")?;
    let preset_b = store.preset(&b).cloned().ok_or("preset not found")?;
    Ok(modrinth::diff_presets(&preset_a, &preset_b))
}

#[tauri::command]
async fn refresh_preset(state: State<'_, AppState>, id: String) -> Result<Preset, String> {
    let preset = {
        let store = lock_store(&state)?;
        store.preset(&id).cloned().ok_or("preset not found")?
    };
    let updated = modrinth::refresh_preset(&state.http, &preset).await?;
    let mut store = lock_store(&state)?;
    if let Some(existing) = store.presets.iter_mut().find(|p| p.id == id) {
        *existing = updated.clone();
    }
    save_store(&state, &store)?;
    Ok(updated)
}

#[tauri::command]
fn apply_preset(
    state: State<'_, AppState>,
    profile_id: String,
    preset_id: String,
) -> Result<Profile, String> {
    let mut store = lock_store(&state)?;
    let preset = store
        .preset(&preset_id)
        .cloned()
        .ok_or("preset not found")?;
    let preset_name = preset.name.clone();
    store.snapshot_profile(&profile_id, &format!("Applied preset {preset_name}"));
    let Some(profile) = store.profile_mut(&profile_id) else {
        return Err("profile not found".into());
    };
    let next = modrinth::preset_to_mods(&preset);
    let mods_dir = mc::instance_dir(&state.dir, profile).join("mods");
    // Applying a preset replaces its mod selection. Jars that only belonged to
    // the previous selection (a mod dropped from the preset, another preset
    // applied earlier, or a different build now pinned) are deleted so the
    // instance cannot load both the old and the new copy.
    for old in profile.mods.iter().filter(|entry| entry.from_preset) {
        if modrinth::keeps_preset_jar(old, &next) {
            continue;
        }
        if let Some(file) = old.file_name.as_deref().filter(|file| !file.is_empty()) {
            let _ = std::fs::remove_file(mods_dir.join(file));
            let _ = std::fs::remove_file(mods_dir.join(format!("{file}.disabled")));
        }
    }
    profile.mods = next;
    profile.preset_id = Some(preset.id.clone());
    profile.loader = preset.loader.clone();
    profile.minecraft = preset.minecraft.clone();
    profile.loader_version = None;
    profile.installed = false;
    let result = profile.clone();
    save_store(&state, &store)?;
    Ok(result)
}

#[tauri::command]
fn export_preset(state: State<'_, AppState>, id: String, path: String) -> Result<(), String> {
    let store = lock_store(&state)?;
    let preset = store.preset(&id).cloned().ok_or("preset not found")?;
    drop(store);
    packs::write_preset_file(&preset, std::path::Path::new(&path))
}

#[tauri::command]
fn import_preset(state: State<'_, AppState>, path: String) -> Result<Preset, String> {
    let file = std::path::Path::new(&path);
    let preset = if path.to_lowercase().ends_with(".json") {
        packs::read_preset_file(file)?
    } else {
        packs::preset_from_pack(file)?
    };
    let mut store = lock_store(&state)?;
    store.presets.push(preset.clone());
    save_store(&state, &store)?;
    Ok(preset)
}

#[tauri::command]
async fn search_mods(
    state: State<'_, AppState>,
    query: String,
    loader: String,
    minecraft: String,
    offset: u64,
) -> Result<modrinth::SearchPage, String> {
    modrinth::search(&state.http, &query, &loader, &minecraft, offset).await
}

#[tauri::command]
async fn mod_versions(
    state: State<'_, AppState>,
    project: String,
    loader: String,
    minecraft: String,
) -> Result<Vec<modrinth::ModVersion>, String> {
    modrinth::versions_for(&state.http, &project, &loader, &minecraft).await
}

#[tauri::command]
async fn search_packs(
    state: State<'_, AppState>,
    query: String,
    minecraft: String,
    offset: u64,
    kind: String,
    source: String,
) -> Result<modrinth::SearchPage, String> {
    let kind = modrinth::ContentKind::parse(&kind)?;
    if source == "curseforge" {
        let key = {
            let store = lock_store(&state)?;
            curseforge::key(store.settings.curseforge_api_key.as_deref())
        };
        curseforge::search_kind(&state.http, &key, &query, "", &minecraft, offset, 20, kind).await
    } else {
        modrinth::search_kind(&state.http, &query, "", &minecraft, offset, kind).await
    }
}

#[tauri::command]
async fn pack_versions(
    state: State<'_, AppState>,
    project: String,
    minecraft: String,
    kind: String,
    source: String,
) -> Result<Vec<modrinth::ModVersion>, String> {
    let kind = modrinth::ContentKind::parse(&kind)?;
    if source == "curseforge" {
        let key = {
            let store = lock_store(&state)?;
            curseforge::key(store.settings.curseforge_api_key.as_deref())
        };
        curseforge::files_kind(&state.http, &key, &project, "", &minecraft, kind).await
    } else {
        modrinth::versions_for_kind(&state.http, &project, "", &minecraft, kind).await
    }
}

#[tauri::command]
fn add_mod(
    state: State<'_, AppState>,
    profile_id: String,
    hit: modrinth::ModHit,
) -> Result<Profile, String> {
    let mut store = lock_store(&state)?;
    {
        let profile = store.profile(&profile_id).ok_or("profile not found")?;
        require_mod_capable(profile)?;
    }
    let already = store
        .profile(&profile_id)
        .map(|profile| {
            profile
                .mods
                .iter()
                .any(|m| m.slug.as_deref() == Some(hit.slug.as_str()))
        })
        .unwrap_or(false);
    if !already {
        store.snapshot_profile(&profile_id, &format!("Added {}", hit.title));
    }
    let Some(profile) = store.profile_mut(&profile_id) else {
        return Err("profile not found".into());
    };
    if !already {
        profile.mods.push(ProfileMod {
            id: new_id(),
            name: hit.title.clone(),
            source: "modrinth".into(),
            slug: Some(hit.slug.clone()),
            version_id: None,
            version: None,
            file_name: None,
            enabled: true,
            icon: hit.icon_url.clone(),
            url: None,
            from_preset: false,
        });
    }
    let result = profile.clone();
    save_store(&state, &store)?;
    Ok(result)
}

/// Adds jars that were put into `mods/` by hand to the profile metadata, so
/// they show up in the Mods tab instead of being invisible. Existing entries
/// are matched by file name (including the `.jar.disabled` form).
fn sync_local_mods_in(state: &AppState, profile_id: &str) -> Result<Profile, String> {
    let profile = lock_store(state)?
        .profile(profile_id)
        .cloned()
        .ok_or("profile not found")?;
    if profile.loader == "vanilla" {
        return Ok(profile);
    }
    let instance = mc::instance_dir(&state.dir, &profile);
    let mods_dir = instance.join("mods");
    std::fs::create_dir_all(&mods_dir).ok();
    let known: HashSet<String> = profile
        .mods
        .iter()
        .filter_map(|entry| entry.file_name.clone())
        .collect();
    let mut additions = Vec::new();
    if let Ok(entries) = std::fs::read_dir(&mods_dir) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            let disabled = name.ends_with(".jar.disabled");
            if !name.ends_with(".jar") && !disabled {
                continue;
            }
            if known.contains(name.as_str()) || known.contains(name.trim_end_matches(".disabled")) {
                continue;
            }
            // A jar dropped in by hand is scanned before it becomes part of the
            // profile. Confirmed malware is quarantined and never listed; a jar
            // the owner explicitly restored is trusted and skipped.
            let trusted = entry
                .metadata()
                .map(|metadata| antimalware::is_trusted(&instance, &name, metadata.len()))
                .unwrap_or(false);
            if !trusted {
                if let Ok(result) = antimalware::scan_jar(&entry.path()) {
                    if result.verdict == "malicious"
                        && antimalware::quarantine_jar(&entry.path(), &instance).is_some()
                    {
                        continue;
                    }
                }
            }
            let meta = modmeta::read_jar(&entry.path()).ok();
            // Store the base jar name; `enabled: false` is what disables it.
            // Keeping `.disabled` in `file_name` made the installer append a
            // second suffix and the mod could never be enabled again.
            let file_name = name.trim_end_matches(".disabled").to_string();
            let fallback = file_name.trim_end_matches(".jar").replace(['-', '_'], " ");
            additions.push(ProfileMod {
                id: new_id(),
                name: meta
                    .as_ref()
                    .map(|meta| meta.name.clone())
                    .unwrap_or(fallback),
                source: "local".into(),
                slug: meta.as_ref().map(|meta| meta.mod_id.clone()),
                version_id: None,
                version: meta.as_ref().map(|meta| meta.version.clone()),
                file_name: Some(file_name),
                enabled: !disabled,
                icon: None,
                url: None,
                from_preset: false,
            });
        }
    }
    // Drop metadata for local jars the user deleted from disk, but leave
    // downloaded builds alone: a failed install should be visible, not vanish.
    let mut stale = Vec::new();
    for entry in profile.mods.iter().filter(|entry| entry.source == "local") {
        if let Some(file) = entry.file_name.as_deref() {
            if !mods_dir.join(file).exists() && !mods_dir.join(format!("{file}.disabled")).exists()
            {
                stale.push(entry.id.clone());
            }
        }
    }
    if additions.is_empty() && stale.is_empty() {
        return Ok(profile);
    }
    let mut store = lock_store(state)?;
    if !additions.is_empty() {
        store.snapshot_profile(
            profile_id,
            &format!(
                "Added {} local mod{}",
                additions.len(),
                if additions.len() == 1 { "" } else { "s" }
            ),
        );
    }
    let Some(target) = store.profile_mut(profile_id) else {
        return Err("profile not found".into());
    };
    target.mods.retain(|entry| !stale.contains(&entry.id));
    target.mods.extend(additions);
    target
        .mods
        .sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    let result = target.clone();
    save_store(state, &store)?;
    Ok(result)
}

#[tauri::command]
fn sync_local_mods(state: State<'_, AppState>, profile_id: String) -> Result<Profile, String> {
    sync_local_mods_in(&state, &profile_id)
}

#[tauri::command]
fn quarantined_mods(
    state: State<'_, AppState>,
    profile_id: String,
) -> Result<Vec<antimalware::QuarantinedJar>, String> {
    let profile = lock_store(&state)?
        .profile(&profile_id)
        .cloned()
        .ok_or("profile not found")?;
    Ok(antimalware::list_quarantined(&mc::instance_dir(
        &state.dir, &profile,
    )))
}

#[tauri::command]
fn restore_quarantined_mod(
    state: State<'_, AppState>,
    profile_id: String,
    stored_name: String,
) -> Result<Profile, String> {
    let profile = lock_store(&state)?
        .profile(&profile_id)
        .cloned()
        .ok_or("profile not found")?;
    if profile.running {
        return Err("Stop the game before restoring a quarantined mod".into());
    }
    let instance = mc::instance_dir(&state.dir, &profile);
    antimalware::restore_quarantined(&instance, &stored_name)?;
    sync_local_mods_in(&state, &profile_id)
}

fn scanned_file_key(name: &str) -> String {
    name.trim_end_matches(".disabled").to_string()
}

/// Scans one mod, or every jar in the profile's mods folder when `mod_id` is
/// absent. Malicious jars are moved to `.weave-quarantine` and their profile
/// entries are removed. All filesystem work stays on one blocking thread.
async fn scan_profile_inner(
    state: &AppState,
    profile_id: &str,
    mod_id: Option<String>,
) -> Result<antimalware::ScanReport, String> {
    let profile = lock_store(state)?
        .profile(profile_id)
        .cloned()
        .ok_or("profile not found")?;
    if profile.running {
        return Err("Stop the game before scanning mods".into());
    }
    let mods_dir = mc::instance_dir(&state.dir, &profile).join("mods");
    let instance = mc::instance_dir(&state.dir, &profile);
    let mut targets: Vec<(Option<String>, PathBuf)> = Vec::new();

    if let Some(mod_id) = mod_id {
        let entry = profile
            .mods
            .iter()
            .find(|entry| entry.id == mod_id)
            .ok_or("mod not found")?;
        let file = entry
            .file_name
            .clone()
            .filter(|file| !file.is_empty())
            .ok_or("this mod has no jar file attached")?;
        let path = if mods_dir.join(&file).exists() {
            mods_dir.join(&file)
        } else if mods_dir.join(format!("{file}.disabled")).exists() {
            mods_dir.join(format!("{file}.disabled"))
        } else {
            return Err(format!(
                "{} is not on disk — rescan the mods folder first",
                entry.name
            ));
        };
        targets.push((Some(entry.name.clone()), path));
    } else if let Ok(entries) = std::fs::read_dir(&mods_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            if !name.ends_with(".jar") && !name.ends_with(".jar.disabled") {
                continue;
            }
            let base = scanned_file_key(&name);
            let mod_name = profile
                .mods
                .iter()
                .find(|item| item.file_name.as_deref() == Some(base.as_str()))
                .map(|item| item.name.clone());
            targets.push((mod_name, path));
        }
    }
    targets.sort_by(|a, b| a.1.cmp(&b.1));

    let results = tokio::task::spawn_blocking(move || {
        targets
            .into_iter()
            .map(|(mod_name, path)| {
                let mut result = antimalware::scan_and_quarantine(&path, &instance);
                result.mod_name = mod_name;
                result
            })
            .collect::<Vec<_>>()
    })
    .await
    .map_err(|error| format!("security scan failed: {error}"))?;

    let removed: HashSet<String> = results
        .iter()
        .filter(|result| result.removed)
        .map(|result| scanned_file_key(&result.file_name))
        .collect();
    if !removed.is_empty() {
        let mut store = lock_store(state)?;
        store.snapshot_profile(profile_id, "Quarantined malicious mods");
        if let Some(target) = store.profile_mut(profile_id) {
            target.mods.retain(|entry| {
                entry
                    .file_name
                    .as_deref()
                    .map(|file| !removed.contains(file))
                    .unwrap_or(true)
            });
        }
        save_store(state, &store)?;
    }

    Ok(antimalware::summarize(profile_id, results))
}

#[tauri::command]
async fn scan_profile_mods(
    app: AppHandle,
    state: State<'_, AppState>,
    profile_id: String,
    mod_id: Option<String>,
) -> Result<antimalware::ScanReport, String> {
    let report = scan_profile_inner(&state, &profile_id, mod_id).await?;
    let _ = app.emit("state-changed", ());
    Ok(report)
}

/// Copies dropped jars into the profile and registers them through the normal
/// local-jar scan, so drag-and-drop and a manual copy behave identically.
#[tauri::command]
fn import_local_mods(
    state: State<'_, AppState>,
    profile_id: String,
    paths: Vec<String>,
) -> Result<Profile, String> {
    let profile = lock_store(&state)?
        .profile(&profile_id)
        .cloned()
        .ok_or("profile not found")?;
    require_mod_capable(&profile)?;
    let mods_dir = mc::instance_dir(&state.dir, &profile).join("mods");
    std::fs::create_dir_all(&mods_dir).map_err(|e| format!("cannot create mods dir: {e}"))?;
    let mut copied = 0usize;
    for raw in paths {
        let source = PathBuf::from(&raw);
        if !source.is_file() {
            continue;
        }
        let file_name = source
            .file_name()
            .map(|name| name.to_string_lossy().to_string())
            .unwrap_or_default();
        let lower = file_name.to_lowercase();
        if !lower.ends_with(".jar") && !lower.ends_with(".jar.disabled") {
            continue;
        }
        let dest = mods_dir.join(&file_name);
        if source == dest {
            copied += 1;
            continue;
        }
        std::fs::copy(&source, &dest).map_err(|e| format!("cannot copy {file_name}: {e}"))?;
        copied += 1;
    }
    if copied == 0 {
        return Err("Drop one or more .jar files to add mods".into());
    }
    sync_local_mods_in(&state, &profile_id)
}

/// Resource packs and shader packs stay zipped. Look inside instead of trusting
/// the extension: both are `.zip`, and a random zip is rejected rather than
/// dumped into the instance.
#[tauri::command]
fn import_resource(
    state: State<'_, AppState>,
    profile_id: String,
    path: String,
) -> Result<String, String> {
    let profile = lock_store(&state)?
        .profile(&profile_id)
        .cloned()
        .ok_or("profile not found")?;
    let source = PathBuf::from(&path);
    let file =
        std::fs::File::open(&source).map_err(|e| format!("cannot open the dropped file: {e}"))?;
    let mut zip =
        zip::ZipArchive::new(file).map_err(|e| format!("not a resource or shader pack: {e}"))?;
    let mut resource = false;
    let mut shader = false;
    for index in 0..zip.len() {
        let name = match zip.by_index(index) {
            Ok(entry) => entry.name().to_string(),
            Err(_) => continue,
        };
        resource |= name == "pack.mcmeta";
        shader |= name.starts_with("shaders/");
        if resource && shader {
            break;
        }
    }
    // A shader pack may also carry pack.mcmeta; prefer the shaders folder so the
    // result does not depend on zip entry order.
    let kind = if shader {
        Some(("shaderpacks", "Shader pack"))
    } else if resource {
        Some(("resourcepacks", "Resource pack"))
    } else {
        None
    };
    let (folder, label) = kind.ok_or("That zip is neither a resource pack nor a shader pack")?;
    let dest_dir = mc::instance_dir(&state.dir, &profile).join(folder);
    std::fs::create_dir_all(&dest_dir).map_err(|e| format!("cannot create {folder}: {e}"))?;
    let name = source.file_name().ok_or("the dropped file has no name")?;
    std::fs::copy(&source, dest_dir.join(name))
        .map_err(|e| format!("cannot copy the {label}: {e}"))?;
    Ok(format!("{label} added"))
}

async fn preflight_report(
    state: &AppState,
    profile: &Profile,
) -> Result<modmeta::PreflightReport, String> {
    let mods_dir = mc::instance_dir(&state.dir, profile).join("mods");
    let profile = profile.clone();
    // Reading hundreds of jars (and nested JarJar jars) is disk-bound. Keep it
    // off the async runtime so the launcher stays responsive on the owner's PC.
    tokio::task::spawn_blocking(move || modmeta::preflight(&profile, &mods_dir))
        .await
        .map_err(|error| format!("compatibility check failed: {error}"))
}

#[tauri::command]
async fn preflight_profile(
    state: State<'_, AppState>,
    profile_id: String,
) -> Result<modmeta::PreflightReport, String> {
    let profile = sync_local_mods_in(&state, &profile_id)?;
    preflight_report(&state, &profile).await
}

/// Hide the launch warning until the error count changes. The check itself is
/// never disabled: the profile settings still show the full report on demand.
#[tauri::command]
fn ignore_preflight(
    state: State<'_, AppState>,
    profile_id: String,
    errors: u32,
    signature: String,
) -> Result<Profile, String> {
    let mut store = lock_store(&state)?;
    let profile = store.profile_mut(&profile_id).ok_or("profile not found")?;
    profile.ignored_preflight_errors = errors;
    profile.ignored_preflight_signature = signature;
    let result = profile.clone();
    save_store(&state, &store)?;
    Ok(result)
}

fn disable_mod_in(state: &AppState, profile_id: &str, mod_id: &str) -> Result<(), String> {
    let mut store = lock_store(state)?;
    let name = store
        .profile(profile_id)
        .and_then(|profile| profile.mods.iter().find(|entry| entry.id == mod_id))
        .map(|entry| entry.name.clone())
        .ok_or("mod not found")?;
    store.snapshot_profile(profile_id, &format!("Disabled {name}"));
    let profile = store.profile_mut(profile_id).ok_or("profile not found")?;
    if let Some(entry) = profile.mods.iter_mut().find(|entry| entry.id == mod_id) {
        entry.enabled = false;
    }
    save_store(state, &store)
}

/// Hand-added jars cannot be re-downloaded from a project page. Park them in a
/// hidden folder when they are removed, so rolling back a snapshot can put the
/// exact file back instead of leaving an entry with no jar behind.
fn snapshot_trash_key(value: &str) -> String {
    let key = value
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, '-' | '_') {
                character
            } else {
                '_'
            }
        })
        .take(80)
        .collect::<String>();
    if key.is_empty() {
        "unknown".into()
    } else {
        key
    }
}

fn prune_snapshot_trash(trash: &std::path::Path) {
    let Ok(entries) = std::fs::read_dir(trash) else {
        return;
    };
    let mut files: Vec<(std::time::SystemTime, u64, std::path::PathBuf)> = entries
        .flatten()
        .filter_map(|entry| {
            let metadata = entry.metadata().ok()?;
            if !metadata.is_file() {
                return None;
            }
            let modified = metadata.modified().unwrap_or(std::time::UNIX_EPOCH);
            Some((modified, metadata.len(), entry.path()))
        })
        .collect();
    files.sort_by(|a, b| b.0.cmp(&a.0));
    let mut total = 0u64;
    for (index, (_, size, path)) in files.iter().enumerate() {
        total += *size;
        if index >= 40 || (total > 256 * 1024 * 1024 && index > 0) {
            let _ = std::fs::remove_file(path);
        }
    }
}

pub(crate) fn park_or_remove_jar(mods_dir: &std::path::Path, name: &str, source: &str, key: &str) {
    let keep = matches!(source, "local" | "url");
    let trash = mods_dir.join(".snapshot-trash");
    let mut candidates = vec![name.to_string(), format!("{name}.disabled")];
    candidates.dedup();
    for candidate in candidates {
        let path = mods_dir.join(&candidate);
        if !path.exists() {
            continue;
        }
        if !keep {
            let _ = std::fs::remove_file(path);
            continue;
        }
        if std::fs::create_dir_all(&trash).is_err() {
            let _ = std::fs::remove_file(path);
            continue;
        }
        let target = trash.join(format!(
            "{}-{}-{candidate}",
            new_id(),
            snapshot_trash_key(key)
        ));
        if std::fs::rename(&path, &target).is_err() {
            if std::fs::copy(&path, &target).is_ok() {
                let _ = std::fs::remove_file(path);
            }
        }
    }
    prune_snapshot_trash(&trash);
}

fn restore_parked_jar(mods_dir: &std::path::Path, name: &str, enabled: bool, key: &str) -> bool {
    let target = mods_dir.join(if enabled {
        name.to_string()
    } else {
        format!("{name}.disabled")
    });
    if target.exists() {
        return true;
    }
    let trash = mods_dir.join(".snapshot-trash");
    let Ok(entries) = std::fs::read_dir(&trash) else {
        return false;
    };
    let mut exact_matches: Vec<(std::time::SystemTime, std::path::PathBuf)> = Vec::new();
    let mut legacy_matches: Vec<(std::time::SystemTime, std::path::PathBuf)> = Vec::new();
    let key = snapshot_trash_key(key);
    let exact = format!("-{key}-{name}");
    let exact_disabled = format!("-{key}-{name}.disabled");
    let legacy = format!("-{name}");
    let legacy_disabled = format!("-{name}.disabled");
    for entry in entries.flatten() {
        let path = entry.path();
        let file_name = entry.file_name().to_string_lossy().to_string();
        let is_exact = file_name.ends_with(&exact) || file_name.ends_with(&exact_disabled);
        let is_legacy = file_name.ends_with(&legacy) || file_name.ends_with(&legacy_disabled);
        if !is_exact && !is_legacy {
            continue;
        }
        let modified = entry
            .metadata()
            .and_then(|meta| meta.modified())
            .unwrap_or(std::time::UNIX_EPOCH);
        if is_exact {
            exact_matches.push((modified, path));
        } else {
            legacy_matches.push((modified, path));
        }
    }
    let matches = if exact_matches.is_empty() {
        legacy_matches
    } else {
        exact_matches
    };
    let Some((_, source)) = matches.into_iter().max_by_key(|(modified, _)| *modified) else {
        return false;
    };
    if std::fs::copy(source, &target).is_ok() {
        true
    } else {
        false
    }
}

fn remove_mod_in(state: &AppState, profile_id: &str, mod_id: &str) -> Result<Profile, String> {
    let mut store = lock_store(state)?;
    let profile = store
        .profile(profile_id)
        .cloned()
        .ok_or("profile not found")?;
    let removed = profile
        .mods
        .iter()
        .find(|entry| entry.id == mod_id)
        .cloned();
    if removed.is_some() {
        store.snapshot_profile(
            profile_id,
            &format!(
                "Removed {}",
                removed
                    .as_ref()
                    .map(|entry| entry.name.as_str())
                    .unwrap_or("a mod")
            ),
        );
    }
    let profile = store.profile_mut(profile_id).ok_or("profile not found")?;
    profile.mods.retain(|entry| entry.id != mod_id);
    let result = profile.clone();
    save_store(state, &store)?;
    if let Some(entry) = removed {
        if let Some(name) = entry.file_name {
            if !result
                .mods
                .iter()
                .any(|item| item.file_name.as_deref() == Some(name.as_str()))
            {
                let dir = mc::instance_dir(&state.dir, &result).join("mods");
                park_or_remove_jar(
                    &dir,
                    &name,
                    &entry.source,
                    entry.version_id.as_deref().unwrap_or(&entry.id),
                );
            }
        }
    }
    Ok(result)
}

/// One-click repair for a preflight issue. Each action is deliberately narrow:
/// install exactly the missing mod id, disable the offending jar, remove a
/// duplicate, or move a stale build to its newest compatible version.
#[tauri::command]
async fn fix_preflight(
    state: State<'_, AppState>,
    profile_id: String,
    issue_id: String,
) -> Result<modmeta::PreflightReport, String> {
    // Fixes move jars around; doing that under a live game corrupts the running
    // mod set and can crash it. Stop the game first.
    {
        let store = lock_store(&state)?;
        if store
            .profile(&profile_id)
            .map(|p| p.running)
            .unwrap_or(false)
        {
            return Err("Stop the game before changing mods".into());
        }
    }
    let profile = sync_local_mods_in(&state, &profile_id)?;
    let report = preflight_report(&state, &profile).await?;
    let issue = report
        .issues
        .into_iter()
        .find(|issue| issue.id == issue_id)
        .ok_or("that problem is no longer present")?;
    let fix = issue.fix.ok_or("this problem has no automatic fix")?;
    match fix.kind.as_str() {
        "remove" => {
            remove_mod_in(&state, &profile_id, &fix.value)?;
        }
        "disable" => {
            disable_mod_in(&state, &profile_id, &fix.value)?;
        }
        "install" => {
            let page = modrinth::search(
                &state.http,
                &fix.value,
                &profile.loader,
                &profile.minecraft,
                0,
            )
            .await?;
            let wanted = fix.value.to_lowercase().replace(['-', ' '], "_");
            let hit = page
                .hits
                .into_iter()
                .find(|hit| {
                    hit.slug.to_lowercase().replace(['-', ' '], "_") == wanted
                        || hit.title.to_lowercase().replace(['-', ' '], "_") == wanted
                })
                .ok_or_else(|| format!("Could not find {} on Modrinth", fix.value))?;
            let version =
                modrinth::best_version(&state.http, &hit.slug, &profile.loader, &profile.minecraft)
                    .await?
                    .ok_or_else(|| {
                        format!(
                            "No {} build for {} {}",
                            fix.value, profile.loader, profile.minecraft
                        )
                    })?;
            let mods_dir = mc::instance_dir(&state.dir, &profile).join("mods");
            let file_name = install_mod_build(
                &state.http,
                &mods_dir,
                None,
                None,
                None,
                &version,
                &hit.title,
            )
            .await?;
            let mut store = lock_store(&state)?;
            store.snapshot_profile(&profile_id, &format!("Installed missing {}", hit.title));
            let target = store.profile_mut(&profile_id).ok_or("profile not found")?;
            if !target
                .mods
                .iter()
                .any(|entry| entry.slug.as_deref() == Some(hit.slug.as_str()))
            {
                target.mods.push(ProfileMod {
                    id: new_id(),
                    name: hit.title.clone(),
                    source: "modrinth".into(),
                    slug: Some(hit.slug.clone()),
                    version_id: Some(version.id.clone()),
                    version: Some(version.version_number.clone()),
                    file_name: Some(file_name),
                    enabled: true,
                    icon: hit.icon_url.clone(),
                    url: None,
                    from_preset: false,
                });
            }
            save_store(&state, &store)?;
        }
        "update" | "redownload" => {
            let entry = profile
                .mods
                .iter()
                .find(|entry| entry.id == fix.value)
                .cloned()
                .ok_or("mod not found")?;
            let key = curseforge::key(lock_store(&state)?.settings.curseforge_api_key.as_deref());
            let build = if entry.source == "curseforge" {
                newest_cf_version(
                    &state.http,
                    &key,
                    &entry,
                    &profile.loader,
                    &profile.minecraft,
                )
                .await
                .ok_or("no CurseForge build for this version")?
            } else {
                let slug = entry
                    .slug
                    .clone()
                    .filter(|slug| !slug.is_empty())
                    .ok_or("this mod has no project attached")?;
                modrinth::best_version(&state.http, &slug, &profile.loader, &profile.minecraft)
                    .await?
                    .ok_or("no compatible build for this version")?
            };
            let mods_dir = mc::instance_dir(&state.dir, &profile).join("mods");
            let file_name = install_mod_build(
                &state.http,
                &mods_dir,
                entry.file_name.as_deref(),
                Some(entry.source.as_str()),
                entry.version_id.as_deref(),
                &build,
                &entry.name,
            )
            .await?;
            commit_mod_build(
                &state,
                &profile_id,
                &entry.id,
                &build,
                file_name,
                &format!("Fixed {} to {}", entry.name, build.version_number),
            )?;
        }
        other => return Err(format!("unknown automatic fix: {other}")),
    }
    let profile = sync_local_mods_in(&state, &profile_id)?;
    preflight_report(&state, &profile).await
}

#[tauri::command]
fn duplicate_profile(state: State<'_, AppState>, id: String) -> Result<Profile, String> {
    let mut store = lock_store(&state)?;
    let source = store.profile(&id).cloned().ok_or("profile not found")?;
    let mut copy = source.clone();
    copy.id = new_id();
    copy.name = format!("{} copy", source.name);
    let used: HashSet<String> = store
        .profiles
        .iter()
        .map(|item| item.folder.to_lowercase())
        .filter(|folder| !folder.is_empty())
        .collect();
    copy.folder = unique_profile_folder(&copy.name, &copy.id, &used);
    copy.created = now();
    copy.last_played = None;
    copy.playtime_seconds = 0;
    copy.running = false;
    copy.installed = false;
    copy.pinned = false;
    for entry in copy.mods.iter_mut() {
        entry.id = new_id();
    }
    store.profiles.push(copy.clone());
    save_store(&state, &store)?;
    Ok(copy)
}

/// Adds a mod pinned to one exact version, so the installer downloads that build
/// instead of whatever is newest.
#[tauri::command]
async fn add_mod_version(
    app: AppHandle,
    state: State<'_, AppState>,
    profile_id: String,
    hit: modrinth::ModHit,
    version: modrinth::ModVersion,
    source: String,
) -> Result<Profile, String> {
    add_mod_build(&app, &state, &profile_id, &hit, &version, &source).await
}

/// Add without opening the version picker: resolve the newest compatible build
/// on the same source, then install it exactly like a picked build.
#[tauri::command]
async fn add_mod_latest(
    app: AppHandle,
    state: State<'_, AppState>,
    profile_id: String,
    hit: modrinth::ModHit,
    source: String,
) -> Result<Profile, String> {
    let (loader, minecraft, cf_key) = {
        let store = lock_store(&state)?;
        let profile = store.profile(&profile_id).ok_or("profile not found")?;
        require_mod_capable(profile)?;
        (
            profile.loader.clone(),
            profile.minecraft.clone(),
            curseforge::key(store.settings.curseforge_api_key.as_deref()),
        )
    };
    let version = if source == "curseforge" {
        curseforge::best_file_kind(
            &state.http,
            &cf_key,
            &hit.project_id,
            &loader,
            &minecraft,
            modrinth::ContentKind::Mod,
        )
        .await?
    } else {
        modrinth::best_version(&state.http, &hit.slug, &loader, &minecraft).await?
    };
    let version = version.ok_or_else(|| {
        format!(
            "No build of {} supports {} {}",
            hit.title, loader, minecraft
        )
    })?;
    add_mod_build(&app, &state, &profile_id, &hit, &version, &source).await
}

#[derive(Clone, Debug)]
struct DependencySpec {
    source: &'static str,
    project: Option<String>,
    version: Option<String>,
}

#[derive(Clone, Debug)]
struct PlannedDependency {
    source: &'static str,
    project: String,
    build: modrinth::ModVersion,
}

/// Required dependencies of one build, with the exact version id kept when the
/// author pinned one. Older payloads only carry the two flat lists.
fn required_dependency_specs(
    build: &modrinth::ModVersion,
    source: &'static str,
) -> Vec<DependencySpec> {
    if source == "curseforge" {
        return build
            .required_projects
            .iter()
            .map(|project| DependencySpec {
                source,
                project: Some(project.clone()),
                version: None,
            })
            .collect();
    }
    if !build.dependencies.is_empty() {
        return build
            .dependencies
            .iter()
            .filter(|dep| dep.dependency_type == "required")
            .filter(|dep| dep.project_id.is_some() || dep.version_id.is_some())
            .map(|dep| DependencySpec {
                source,
                project: dep.project_id.clone(),
                version: dep.version_id.clone(),
            })
            .collect();
    }
    let mut specs: Vec<DependencySpec> = build
        .required_projects
        .iter()
        .map(|project| DependencySpec {
            source,
            project: Some(project.clone()),
            version: None,
        })
        .collect();
    for version in &build.required_versions {
        if !specs
            .iter()
            .any(|spec| spec.version.as_deref() == Some(version.as_str()))
        {
            specs.push(DependencySpec {
                source,
                project: None,
                version: Some(version.clone()),
            });
        }
    }
    specs
}

fn build_supports(build: &modrinth::ModVersion, loader: &str, minecraft: &str) -> bool {
    let mc_ok = build.game_versions.is_empty()
        || build
            .game_versions
            .iter()
            .any(|version| version == minecraft);
    let loader_ok = build.loaders.is_empty()
        || build
            .loaders
            .iter()
            .any(|name| name.eq_ignore_ascii_case(loader));
    mc_ok && loader_ok
}

/// Resolves the transitive required dependencies of a mod before it is added,
/// skipping anything the profile already contains. Returning the whole plan
/// first means a missing dependency fails the add before metadata is written.
async fn plan_mod_dependencies(
    state: &AppState,
    profile: &Profile,
    root: &modrinth::ModVersion,
    root_source: &str,
    root_project: &str,
) -> Result<Vec<PlannedDependency>, String> {
    let loader = profile.loader.clone();
    let minecraft = profile.minecraft.clone();
    let cf_key = curseforge::key(
        lock_store(state)?
            .settings
            .curseforge_api_key
            .as_deref(),
    );
    let installed = profile.mods.clone();
    let mut known: HashSet<String> = installed
        .iter()
        .filter(|entry| entry.source == "curseforge")
        .filter_map(|entry| entry.slug.clone())
        .filter(|slug| slug.chars().all(|character| character.is_ascii_digit()))
        .collect();
    let slugs: Vec<String> = installed
        .iter()
        .filter(|entry| entry.source == "modrinth")
        .filter_map(|entry| entry.slug.clone())
        .filter(|slug| !slug.is_empty())
        .collect();
    if let Ok(ids) = modrinth::project_ids(&state.http, &slugs).await {
        known.extend(ids);
    }
    for entry in &installed {
        if let Some(slug) = entry.slug.as_ref().filter(|slug| !slug.is_empty()) {
            known.insert(slug.clone());
        }
    }
    known.insert(root_project.to_string());
    known.insert(root.project_id.clone());

    let mut queue = required_dependency_specs(
        root,
        if root_source == "curseforge" {
            "curseforge"
        } else {
            "modrinth"
        },
    );
    let mut cursor = 0usize;
    let mut planned = Vec::new();
    while cursor < queue.len() {
        if cursor >= 128 {
            return Err("dependency chain is too large to install safely".into());
        }
        let spec = queue[cursor].clone();
        cursor += 1;
        if spec
            .project
            .as_ref()
            .map(|project| known.contains(project))
            .unwrap_or(false)
        {
            continue;
        }
        // A dependency that only names a pinned build is satisfied when that
        // exact build is already recorded, without another API lookup.
        if spec
            .version
            .as_deref()
            .map(|version| {
                installed
                    .iter()
                    .any(|entry| entry.version_id.as_deref() == Some(version))
            })
            .unwrap_or(false)
        {
            continue;
        }
        let (project, build) = if spec.source == "curseforge" {
            let project = spec
                .project
                .clone()
                .ok_or("CurseForge dependency has no project id")?;
            let build = if let Some(id) = spec.version.as_ref().filter(|id| !id.is_empty()) {
                curseforge::file(&state.http, &cf_key, &project, id)
                    .await?
                    .ok_or_else(|| {
                        format!("Required CurseForge file {id} is no longer available")
                    })?
            } else {
                curseforge::files(&state.http, &cf_key, &project, &loader, &minecraft)
                    .await?
                    .into_iter()
                    .next()
                    .ok_or_else(|| {
                        format!(
                            "Required CurseForge dependency {project} has no build for {loader} {minecraft}"
                        )
                    })?
            };
            (project, build)
        } else if let Some(id) = spec.version.as_ref().filter(|id| !id.is_empty()) {
            let build = modrinth::version_by_id(&state.http, id).await?;
            if !build_supports(&build, &loader, &minecraft) {
                return Err(format!(
                    "Required dependency {} is not built for {loader} {minecraft}",
                    build.name
                ));
            }
            (build.project_id.clone(), build)
        } else if let Some(project) = spec.project.clone() {
            let build = modrinth::best_version(&state.http, &project, &loader, &minecraft)
                .await?
                .ok_or_else(|| {
                    format!(
                        "Required dependency {project} has no build for {loader} {minecraft}"
                    )
                })?;
            (project, build)
        } else {
            continue;
        };
        if known.contains(&project) {
            continue;
        }
        if !build_supports(&build, &loader, &minecraft) {
            return Err(format!(
                "Required dependency {} is not built for {loader} {minecraft}",
                build.name
            ));
        }
        if build.file.is_none() {
            return Err(format!(
                "Required dependency {} has no downloadable file",
                build.name
            ));
        }
        known.insert(project.clone());
        queue.extend(required_dependency_specs(&build, spec.source));
        planned.push(PlannedDependency {
            source: spec.source,
            project,
            build,
        });
    }
    Ok(planned)
}

async fn add_mod_build(
    app: &AppHandle,
    state: &AppState,
    profile_id: &str,
    hit: &modrinth::ModHit,
    version: &modrinth::ModVersion,
    source: &str,
) -> Result<Profile, String> {
    let profile = {
        let store = lock_store(state)?;
        let profile = store.profile(&profile_id).ok_or("profile not found")?;
        require_mod_capable(profile)?;
        profile.clone()
    };
    let is_cf = source == "curseforge";
    // CurseForge only accepts numeric project ids; its search hits expose the
    // page slug separately, so storing the slug here dead-ends the Version tab.
    let slug = if is_cf || hit.slug.is_empty() {
        hit.project_id.clone()
    } else {
        hit.slug.clone()
    };
    let existing = profile.mods.iter().find(|m| {
        m.slug.as_deref() == Some(slug.as_str()) || m.name.eq_ignore_ascii_case(&hit.title)
    });
    let existing_id = existing.map(|m| m.id.clone());
    let previous_file = existing.and_then(|m| m.file_name.clone());
    let previous_source = existing.map(|m| m.source.clone());
    let previous_version = existing.and_then(|m| m.version_id.clone());
    // picking a different build of a preset mod keeps it in the preset tab
    let from_preset = existing.map(|m| m.from_preset).unwrap_or(false);
    let mods_dir = mc::instance_dir(&state.dir, &profile).join("mods");

    // Install required dependencies first, so a missing dependency stops the add
    // before the selected jar and its metadata are committed.
    let dependencies = plan_mod_dependencies(
        state,
        &profile,
        version,
        if is_cf { "curseforge" } else { "modrinth" },
        &hit.project_id,
    )
    .await?;
    let mut dependency_entries = Vec::new();
    for dependency in dependencies {
        let name = if dependency.build.name.trim().is_empty() {
            dependency.project.clone()
        } else {
            dependency.build.name.clone()
        };
        let file_name = install_mod_build(
            &state.http,
            &mods_dir,
            None,
            None,
            None,
            &dependency.build,
            &name,
        )
        .await?;
        dependency_entries.push(ProfileMod {
            id: new_id(),
            name,
            source: dependency.source.into(),
            slug: Some(dependency.project),
            version_id: Some(dependency.build.id.clone()),
            version: Some(dependency.build.version_number.clone()),
            file_name: Some(file_name),
            enabled: true,
            icon: None,
            url: None,
            from_preset,
        });
    }

    // Download before writing metadata: the profile and the mods folder stay in sync.
    let file_name = install_mod_build(
        &state.http,
        &mods_dir,
        previous_file.as_deref(),
        previous_source.as_deref(),
        previous_version.as_deref(),
        &version,
        &hit.title,
    )
    .await?;
    let entry = ProfileMod {
        id: existing_id.clone().unwrap_or_else(new_id),
        name: hit.title.clone(),
        source: if is_cf {
            "curseforge".into()
        } else {
            "modrinth".into()
        },
        slug: Some(slug.clone()),
        version_id: Some(version.id.clone()),
        version: Some(version.version_number.clone()),
        file_name: Some(file_name),
        enabled: true,
        icon: hit.icon_url.clone(),
        url: None,
        from_preset,
    };
    let mut store = lock_store(state)?;
    store.snapshot_profile(
        &profile_id,
        &format!("Set {} to {}", hit.title, version.version_number),
    );
    let Some(profile) = store.profile_mut(&profile_id) else {
        return Err("profile not found".into());
    };
    for dependency in dependency_entries {
        let already = profile.mods.iter().any(|m| {
            m.slug.as_deref() == dependency.slug.as_deref()
                || m.name.eq_ignore_ascii_case(&dependency.name)
        });
        if !already {
            profile.mods.push(dependency);
        }
    }
    if let Some(existing) = profile
        .mods
        .iter_mut()
        .find(|m| Some(&m.id) == existing_id.as_ref())
    {
        *existing = entry;
    } else if let Some(existing) = profile
        .mods
        .iter_mut()
        .find(|m| m.slug.as_deref() == Some(slug.as_str()))
    {
        *existing = entry;
    } else {
        profile.mods.push(entry);
    }
    let result = profile.clone();
    save_store(state, &store)?;
    drop(store);
    let _ = app.emit("state-changed", ());
    Ok(result)
}

const PACK_MANIFEST: &str = ".weave-packs.json";

fn read_pack_manifest(path: &Path) -> HashMap<String, String> {
    std::fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

/// Downloads a resource or shader pack into its instance folder. Packs are not
/// tracked in the profile, so the installed list stays a view of the real folder.
async fn install_pack_build(
    state: &AppState,
    profile_id: &str,
    hit: &modrinth::ModHit,
    version: &modrinth::ModVersion,
    kind: modrinth::ContentKind,
) -> Result<String, String> {
    let profile = lock_store(state)?
        .profile(profile_id)
        .cloned()
        .ok_or("profile not found")?;
    let file = version
        .file
        .clone()
        .ok_or_else(|| format!("{}: this build has no downloadable file", hit.title))?;
    let instance = mc::instance_dir(&state.dir, &profile);
    let dir = instance.join(kind.folder());
    tokio::fs::create_dir_all(&dir)
        .await
        .map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    // Packs are not stored in the profile, but switching versions must replace
    // the old zip instead of leaving two builds for the game to load.
    let manifest_path = instance.join(PACK_MANIFEST);
    let key = format!("{}:{}", kind.folder(), hit.project_id);
    let mut installed = read_pack_manifest(&manifest_path);
    let previous = installed.get(&key).cloned();
    mc::install::download_to(
        &state.http,
        &file.url,
        &dir.join(&file.filename),
        file.sha1.as_deref(),
    )
    .await
    .map_err(|e| format!("{}: download failed: {e}", hit.title))?;
    if let Some(old) = previous {
        if old != file.filename {
            let path = dir.join(&old);
            if path.exists() {
                let _ = tokio::fs::remove_file(path).await;
            }
        }
    }
    installed.insert(key, file.filename.clone());
    let _ = std::fs::write(
        &manifest_path,
        serde_json::to_vec_pretty(&installed).unwrap_or_default(),
    );
    Ok(format!("{} added", hit.title))
}

#[tauri::command]
async fn install_pack_version(
    state: State<'_, AppState>,
    profile_id: String,
    hit: modrinth::ModHit,
    version: modrinth::ModVersion,
    kind: String,
) -> Result<String, String> {
    let kind = modrinth::ContentKind::parse(&kind)?;
    if kind == modrinth::ContentKind::Mod {
        return Err("mods must use add_mod_version".into());
    }
    install_pack_build(&state, &profile_id, &hit, &version, kind).await
}

#[tauri::command]
async fn install_pack_latest(
    state: State<'_, AppState>,
    profile_id: String,
    hit: modrinth::ModHit,
    kind: String,
    source: String,
) -> Result<String, String> {
    let kind = modrinth::ContentKind::parse(&kind)?;
    if kind == modrinth::ContentKind::Mod {
        return Err("mods must use add_mod_latest".into());
    }
    let (minecraft, cf_key) = {
        let store = lock_store(&state)?;
        let profile = store.profile(&profile_id).ok_or("profile not found")?;
        (
            profile.minecraft.clone(),
            curseforge::key(store.settings.curseforge_api_key.as_deref()),
        )
    };
    let version = if source == "curseforge" {
        curseforge::best_file_kind(&state.http, &cf_key, &hit.project_id, "", &minecraft, kind)
            .await?
    } else {
        modrinth::best_version_kind(&state.http, &hit.slug, "", &minecraft, kind).await?
    };
    let version = version.ok_or_else(|| {
        format!(
            "No {} build of {} supports Minecraft {}",
            if kind == modrinth::ContentKind::Shader {
                "shader"
            } else {
                "resource pack"
            },
            hit.title,
            minecraft
        )
    })?;
    install_pack_build(&state, &profile_id, &hit, &version, kind).await
}

#[tauri::command]
fn remove_mod(
    state: State<'_, AppState>,
    profile_id: String,
    mod_id: String,
) -> Result<Profile, String> {
    let mut store = lock_store(&state)?;
    let removed_name = store
        .profile(&profile_id)
        .and_then(|profile| profile.mods.iter().find(|m| m.id == mod_id))
        .map(|entry| entry.name.clone());
    store.snapshot_profile(
        &profile_id,
        &format!("Removed {}", removed_name.as_deref().unwrap_or("a mod")),
    );
    let Some(profile) = store.profile_mut(&profile_id) else {
        return Err("profile not found".into());
    };
    let removed = profile.mods.iter().find(|m| m.id == mod_id).cloned();
    profile.mods.retain(|m| m.id != mod_id);
    let result = profile.clone();
    save_store(&state, &store)?;
    drop(store);
    // Remove the jar too, otherwise the mod the user deleted keeps loading —
    // unless another entry still points at the same file.
    if let Some(entry) = removed {
        if let Some(name) = entry.file_name {
            let shared = result
                .mods
                .iter()
                .any(|m| m.file_name.as_deref() == Some(name.as_str()));
            if !shared {
                let dir = mc::instance_dir(&state.dir, &result).join("mods");
                park_or_remove_jar(
                    &dir,
                    &name,
                    &entry.source,
                    entry.version_id.as_deref().unwrap_or(&entry.id),
                );
            }
        }
    }
    Ok(result)
}

#[tauri::command]
fn toggle_mod(
    state: State<'_, AppState>,
    profile_id: String,
    mod_id: String,
) -> Result<Profile, String> {
    let mut store = lock_store(&state)?;
    let Some(profile) = store.profile_mut(&profile_id) else {
        return Err("profile not found".into());
    };
    if let Some(entry) = profile.mods.iter_mut().find(|m| m.id == mod_id) {
        entry.enabled = !entry.enabled;
    }

    let result = profile.clone();
    save_store(&state, &store)?;
    Ok(result)
}

/// Mods need a loader to attach to. Every command that would add or change a jar
/// refuses on a vanilla profile, so its Mods tab cannot merge dead entries.
pub(crate) fn require_mod_capable(profile: &Profile) -> Result<(), String> {
    if profile.loader == "vanilla" {
        return Err(
            "Vanilla profiles don't load mods — set the loader to Fabric or NeoForge first.".into(),
        );
    }
    Ok(())
}

/// Downloads everything a profile needs without starting the game.
async fn ensure_profile(
    app: &AppHandle,
    state: &AppState,
    profile_id: &str,
) -> Result<Profile, String> {
    let (mut profile, settings) = {
        let store = lock_store(state)?;
        let profile = store
            .profile(profile_id)
            .cloned()
            .ok_or("profile not found")?;
        (profile, store.settings.clone())
    };
    let paths = mc::McPaths::new(&state.dir);
    let manifest = get_manifest(state).await?;
    let app_handle = app.clone();
    let pid = profile.id.clone();
    let progress = move |message: &str| {
        emit_progress(&app_handle, &pid, message, false, None);
    };

    if profile.loader == "fabric" && profile.loader_version.is_none() {
        profile.loader_version =
            Some(install::latest_fabric_loader(&state.http, &profile.minecraft).await?);
    }
    if matches!(profile.loader.as_str(), "neoforge" | "weave")
        && profile.loader_version.is_none()
    {
        profile.loader_version =
            Some(install::pick_neoforge_version(&state.http, &profile.minecraft).await?);
    }

    let instance = mc::instance_dir(&state.dir, &profile);
    let mods_dir = instance.join("mods");

    progress(if profile.loader == "vanilla" {
        "Installing Minecraft"
    } else {
        "Installing loader"
    });
    launch::ensure_installed(
        &state.http,
        &paths,
        &profile,
        &manifest,
        6,
        settings.java_path.as_deref(),
        &progress,
    )
    .await?;

    // Weave hosts NeoForge; Fabric mods are made runnable by the Connector +
    // Forgified Fabric API bridge, downloaded unmodified and hash-verified.
    if profile.loader == "weave" {
        progress("Installing Fabric compatibility layer");
        bridge::ensure(
            &state.http,
            &mods_dir,
            &profile.minecraft,
            &progress,
        )
        .await?;
    }

    // A vanilla profile has no loader to put mods into: skip the mod pass (and
    // its network calls) entirely. Any mods listed on the profile are kept so
    // switching back to Fabric/NeoForge picks them up again.
    let mut mods_changed = false;
    if profile.loader == "vanilla" {
        progress("Vanilla profile — no mods to install");
    } else {
        progress("Resolving mods");
        let installed_mods = modrinth::install_mods(
            &state.http,
            &mods_dir,
            &profile.mods,
            &profile.loader,
            &profile.minecraft,
            settings.curseforge_api_key.as_deref(),
            &progress,
        )
        .await?;
        mods_changed = installed_mods != profile.mods;
        profile.mods = installed_mods;
    }
    profile.installed = true;

    let mut store = lock_store(state)?;
    if mods_changed {
        store.snapshot_profile(&profile.id, "Installed mod dependencies");
    }
    if let Some(existing) = store.profile_mut(&profile.id) {
        existing.mods = profile.mods.clone();
        existing.loader_version = profile.loader_version.clone();
        existing.installed = true;
    }
    save_store(state, &store)?;
    drop(store);

    emit_progress(app, &profile.id, "Ready", true, None);
    Ok(profile)
}

#[tauri::command]
async fn install_profile(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<Profile, String> {
    let st = state.inner();
    let app_clone = app.clone();
    let profile_id = id.clone();
    let result = ensure_profile(&app_clone, st, &profile_id).await;
    if let Err(error) = &result {
        emit_progress(&app, &id, "Install failed", true, Some(error.clone()));
    }
    result
}

/// What the launcher window is showing. The frontend sends this on every page
/// or dialog change; a running game still wins (see `discord::Discord`).
#[tauri::command]
fn set_presence(
    state: State<'_, AppState>,
    details: String,
    context: Option<String>,
) -> Result<(), String> {
    let mut presence = state
        .discord
        .lock()
        .map_err(|_| "presence lock poisoned".to_string())?;
    presence.set_activity(&details, context.as_deref().unwrap_or_default());
    Ok(())
}

/// Owns the "Launching …" Discord activity for one launch attempt. If the
/// launch never reaches "Playing", dropping this guard restores the launcher
/// activity, so a new early return cannot leave the card stuck on "Launching".
struct GamePresence<'a> {
    state: &'a AppState,
    profile_id: String,
    active: bool,
}

impl<'a> GamePresence<'a> {
    fn launching(state: &'a AppState, profile: &Profile) -> Self {
        let profile_id = profile.id.clone();
        if let Ok(mut presence) = state.discord.lock() {
            presence.set_game(
                &profile_id,
                &format!("Launching {}", profile.name),
                &presence_context(profile),
            );
        }
        GamePresence {
            state,
            profile_id,
            active: true,
        }
    }

    fn playing(mut self, profile: &Profile, server: Option<&str>) {
        self.active = false;
        let context = match server.map(str::trim).filter(|address| !address.is_empty()) {
            // Keep the version and mod count visible: Discord clamps line 3.
            Some(address) => format!(
                "{} · {}",
                presence_context(profile),
                address.chars().take(60).collect::<String>()
            ),
            None => presence_context(profile),
        };
        if let Ok(mut presence) = self.state.discord.lock() {
            presence.set_game(&profile.id, &format!("Playing {}", profile.name), &context);
        }
    }
}

impl Drop for GamePresence<'_> {
    fn drop(&mut self) {
        if !self.active {
            return;
        }
        if let Ok(mut presence) = self.state.discord.lock() {
            presence.clear_game(&self.profile_id);
        }
    }
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct GameStarted {
    profile_id: String,
    pid: u32,
    log_file: String,
}

#[tauri::command]
async fn launch_profile(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    server: Option<String>,
) -> Result<GameStarted, String> {
    let st = state.inner();
    if st
        .running
        .lock()
        .map(|running| running.contains_key(&id))
        .unwrap_or(false)
    {
        return Err("This profile is already running".into());
    }
    let launching = lock_store(st)?
        .profile(&id)
        .cloned()
        .ok_or("profile not found")?;
    // Presence starts with the preparation, so friends see "Launching …" while
    // the loader and mods are still downloading instead of a blank launcher.
    // The guard clears it again on every failure path below.
    let presence = GamePresence::launching(st, &launching);
    // Read the jars before starting Java. A missing dependency, a Fabric jar in
    // a NeoForge profile, or two copies of the same mod otherwise only shows up
    // as a crash after the long install. The check is informational: it never
    // stops the launch, so a scan or sync failure is swallowed as well.
    {
        let before = launching.clone();
        if before.loader != "vanilla" {
            if let Ok(synced) = sync_local_mods_in(st, &id) {
                if let Ok(report) = preflight_report(st, &synced).await {
                    if report.errors > 0 {
                        let _ = app.emit(
                            "preflight-issues",
                            serde_json::json!({ "profileId": id, "report": report, "blocking": false }),
                        );
                    }
                }
            }
        }
    }
    let profile = match ensure_profile(&app, st, &id).await {
        Ok(profile) => profile,
        Err(error) => {
            // ensure_profile reports nonterminal install stages; close them so
            // Play cannot stay stuck on "Preparing…" after a failed install.
            emit_progress(&app, &id, "Launch failed", true, Some(error.clone()));
            return Err(error);
        }
    };

    let (account, settings) = {
        let store = lock_store(st)?;
        let Some(account) = store.active_account().cloned() else {
            return Err("Add a Minecraft account first (or an offline account)".into());
        };
        (account, store.settings.clone())
    };
    let account = match auth::ensure_fresh(&st.http, &account).await {
        Ok(fresh) => {
            let mut store = lock_store(st)?;
            if let Some(existing) = store.accounts.iter_mut().find(|a| a.id == fresh.id) {
                *existing = fresh.clone();
            }
            save_store(st, &store)?;
            fresh
        }
        Err(error) => {
            let mut store = lock_store(st)?;
            if let Some(existing) = store.accounts.iter_mut().find(|a| a.id == account.id) {
                existing.expires_at = Some(0);
            }
            save_store(st, &store)?;
            return Err(error);
        }
    };

    let manifest = match get_manifest(st).await {
        Ok(manifest) => manifest,
        Err(error) => return Err(error),
    };
    let paths = mc::McPaths::new(&st.dir);
    let app_handle = app.clone();
    let pid = profile.id.clone();
    let progress = move |message: &str| {
        emit_progress(&app_handle, &pid, message, false, None);
    };

    progress("Preparing launch");
    let prepared = match launch::prepare(
        &st.http,
        &paths,
        &profile,
        &account,
        &manifest,
        &st.dir,
        6,
        settings.java_path.as_deref(),
        server.as_deref(),
        &progress,
    )
    .await
    {
        Ok(prepared) => prepared,
        Err(error) => {
            // A terminal event on every path: Play disables Launch while the
            // progress entry says done=false, so an error must close it too.
            emit_progress(
                &app,
                &profile.id,
                "Launch failed",
                true,
                Some(error.clone()),
            );
            return Err(error);
        }
    };

    let mut child = match launch::spawn(&prepared) {
        Ok(child) => child,
        Err(error) => {
            emit_progress(
                &app,
                &profile.id,
                "Launch failed",
                true,
                Some(error.clone()),
            );
            return Err(error);
        }
    };
    emit_progress(&app, &profile.id, "Running", true, None);
    // Set before the watcher exists: a very short session must not race a
    // "Playing" write against the watcher's clear.
    presence.playing(&profile, server.as_deref());
    let pid_value = child.id().unwrap_or(0);
    if let Some(mut stdout) = child.stdout.take() {
        let log = prepared.log_file.clone();
        tokio::spawn(async move {
            use tokio::io::AsyncWriteExt;
            if let Ok(mut file) = tokio::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&log)
                .await
            {
                let mut buffer = vec![0u8; 8192];
                loop {
                    match tokio::io::AsyncReadExt::read(&mut stdout, &mut buffer).await {
                        Ok(0) | Err(_) => break,
                        Ok(n) => {
                            let _ = file.write_all(&buffer[..n]).await;
                        }
                    }
                }
            }
        });
    }
    if let Some(mut stderr) = child.stderr.take() {
        let log = prepared.log_file.clone();
        tokio::spawn(async move {
            use tokio::io::AsyncWriteExt;
            if let Ok(mut file) = tokio::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&log)
                .await
            {
                let mut buffer = vec![0u8; 8192];
                loop {
                    match tokio::io::AsyncReadExt::read(&mut stderr, &mut buffer).await {
                        Ok(0) | Err(_) => break,
                        Ok(n) => {
                            let _ = file.write_all(&buffer[..n]).await;
                        }
                    }
                }
            }
        });
    }

    let started_at = now();
    let run_id = new_id();
    {
        if let Ok(mut stopping) = st.stopping.lock() {
            stopping.remove(&profile.id);
        }
        {
            let mut running = st.running.lock().map_err(|_| "lock poisoned")?;
            running.insert(profile.id.clone(), pid_value);
        }
        if let Ok(mut session) = st.session.lock() {
            // Keep every launch, not just the newest per profile: the instances
            // window must still show an earlier crash after a relaunch.
            session.push(SessionInstance {
                run_id: run_id.clone(),
                profile_id: profile.id.clone(),
                pid: pid_value,
                name: profile.name.clone(),
                loader: profile.loader.clone(),
                minecraft: profile.minecraft.clone(),
                started: started_at,
                ended: None,
                code: None,
                stopped: false,
                running: true,
                log_file: Some(prepared.log_file.display().to_string()),
            });
        }
        let mut store = lock_store(st)?;
        if let Some(existing) = store.profile_mut(&profile.id) {
            existing.running = true;
            existing.last_played = Some(started_at);
        }
        save_store(st, &store)?;
    }

    let profile_id = profile.id.clone();
    let profile_name = profile.name.clone();
    let log_file = prepared.log_file.display().to_string();
    let app_watcher = app.clone();
    tokio::spawn(async move {
        let status = child.wait().await;
        // The stdout/stderr pumps may still be flushing the crash report; let
        // them finish so the crash dialog reads a complete log.
        tokio::time::sleep(std::time::Duration::from_millis(350)).await;
        let state = app_watcher.state::<AppState>();
        let ended = now();
        let code = status.ok().and_then(|status| status.code());
        let stopped = state
            .stopping
            .lock()
            .map(|mut stopping| {
                let requested = stopping.get(&profile_id).copied() == Some(pid_value);
                if requested {
                    stopping.remove(&profile_id);
                }
                requested
            })
            .unwrap_or(false);
        // Only retire our own process. A relaunch may already have replaced the
        // entry in the map while this watcher was waiting.
        let still_running = {
            let mut running = match state.running.lock() {
                Ok(running) => running,
                Err(_) => return,
            };
            if running.get(&profile_id).copied() == Some(pid_value) {
                running.remove(&profile_id);
            }
            running.contains_key(&profile_id)
        };
        if let Ok(mut session) = state.session.lock() {
            if let Some(entry) = session.iter_mut().find(|entry| entry.run_id == run_id) {
                entry.ended = Some(ended);
                entry.code = code;
                entry.stopped = stopped;
                entry.running = still_running;
            }
        }
        if let Ok(mut store) = state.store.lock() {
            let seconds = ((ended - started_at).max(0) / 1000) as u64;
            if let Some(existing) = store.profiles.iter_mut().find(|p| p.id == profile_id) {
                existing.running = still_running;
                existing.playtime_seconds += seconds;
            }
            store.sessions.push(Session {
                profile_id: profile_id.clone(),
                started: started_at,
                ended,
                seconds,
            });
            let _ = store.save(&state.dir);
        }
        // Back to what the launcher window is doing. The frontend keeps sending
        // its page activity the whole time, so this restores the right line.
        if let Ok(mut presence) = app_watcher.state::<AppState>().discord.lock() {
            presence.clear_game(&profile_id);
        }
        let _ = app_watcher.emit(
            "game-exited",
            serde_json::json!({
                "profileId": profile_id,
                "runId": run_id,
                "name": profile_name,
                "code": code,
                "stopped": stopped,
            }),
        );
        // A crash must not hide behind a minimized launcher (close-on-launch
        // minimizes it): bring the window back so the crash dialog is seen.
        if !stopped && code != Some(0) {
            if let Some(window) = app_watcher.get_webview_window("main") {
                let _ = window.show();
                let _ = window.unminimize();
                let _ = window.set_focus();
            }
        }
    });

    if let Some(window) = app.get_webview_window("main") {
        if settings.close_on_launch {
            let _ = window.minimize();
        }
    }

    Ok(GameStarted {
        profile_id: profile.id,
        pid: pid_value,
        log_file,
    })
}

#[tauri::command]
fn stop_profile(state: State<'_, AppState>, id: String) -> Result<(), String> {
    let pid = {
        let running = state.running.lock().map_err(|_| "lock poisoned")?;
        running.get(&id).copied()
    };
    if let Some(pid) = pid {
        // Mark the exit as requested before killing, so the watcher does not
        // raise a crash dialog for a profile the owner just stopped.
        if let Ok(mut stopping) = state.stopping.lock() {
            stopping.insert(id, pid);
        }
        let _ = std::process::Command::new("kill")
            .arg(pid.to_string())
            .status();
    }
    Ok(())
}

#[tauri::command]
async fn msa_begin(state: State<'_, AppState>) -> Result<auth::DeviceStart, String> {
    auth::device_start(&state.http).await
}

#[tauri::command]
async fn msa_poll(
    state: State<'_, AppState>,
    device_code: String,
) -> Result<Option<PublicAccount>, String> {
    match auth::device_poll(&state.http, &device_code).await? {
        auth::PollResult::Pending => Ok(None),
        auth::PollResult::Ready(account) => {
            let public = PublicAccount::from(&account);
            let mut store = lock_store(&state)?;
            store.accounts.retain(|a| a.id != account.id);
            store.accounts.push(account.clone());
            store.active_account = Some(account.id.clone());
            save_store(&state, &store)?;
            Ok(Some(public))
        }
    }
}

/// Adds or replaces an offline account. A Microsoft account with the same name
/// is never touched: replacing it would delete its tokens and skin session.
pub(crate) fn add_offline_account_in(store: &mut Store, name: &str) -> Result<Account, String> {
    let trimmed = name.trim();
    if trimmed.len() < 3 || trimmed.len() > 16 {
        return Err("Offline usernames must be 3-16 characters".into());
    }
    if store
        .accounts
        .iter()
        .any(|account| account.kind == "msa" && account.name.eq_ignore_ascii_case(trimmed))
    {
        return Err(
            "That name belongs to your Microsoft account; choose a different offline name.".into(),
        );
    }
    let account = auth::offline_account(trimmed);
    store.accounts.retain(|existing| {
        !(existing.kind == "offline" && existing.name.eq_ignore_ascii_case(trimmed))
    });
    store.accounts.push(account.clone());
    store.active_account = Some(account.id.clone());
    Ok(account)
}

#[tauri::command]
fn add_offline_account(state: State<'_, AppState>, name: String) -> Result<PublicAccount, String> {
    let mut store = lock_store(&state)?;
    let account = add_offline_account_in(&mut store, &name)?;
    save_store(&state, &store)?;
    Ok(PublicAccount::from(&account))
}

#[tauri::command]
fn remove_account(state: State<'_, AppState>, id: String) -> Result<(), String> {
    let mut store = lock_store(&state)?;
    store.accounts.retain(|a| a.id != id);
    if store.active_account.as_deref() == Some(&id) {
        store.active_account = store.accounts.first().map(|a| a.id.clone());
    }
    save_store(&state, &store)
}

#[tauri::command]
fn add_server(state: State<'_, AppState>, name: String, address: String) -> Result<Server, String> {
    let mut store = lock_store(&state)?;
    let server = Server {
        id: new_id(),
        name: if name.trim().is_empty() {
            address.clone()
        } else {
            name.trim().to_string()
        },
        address: address.trim().to_string(),
        profile_id: store.active_profile.clone(),
        note: None,
    };
    store.servers.push(server.clone());
    save_store(&state, &store)?;
    Ok(server)
}

#[tauri::command]
fn remove_server(state: State<'_, AppState>, id: String) -> Result<(), String> {
    let mut store = lock_store(&state)?;
    store.servers.retain(|s| s.id != id);
    save_store(&state, &store)
}

#[tauri::command]
async fn ping_servers(state: State<'_, AppState>) -> Result<Vec<ping::ServerStatus>, String> {
    let servers = {
        let store = lock_store(&state)?;
        store
            .servers
            .iter()
            .map(|s| (s.id.clone(), s.address.clone()))
            .collect::<Vec<_>>()
    };
    tauri::async_runtime::spawn_blocking(move || ping::query_many(servers))
        .await
        .map_err(|e| format!("ping task failed: {e}"))
}

#[tauri::command]
fn save_settings(
    app: AppHandle,
    state: State<'_, AppState>,
    settings: Settings,
) -> Result<Settings, String> {
    let (previous, saved) = {
        let mut store = lock_store(&state)?;
        let previous = store.settings.clone();
        store.settings = settings.clone();
        save_store(&state, &store)?;
        (previous, store.settings.clone())
    };
    let mcp_changed = previous.mcp_enabled != saved.mcp_enabled
        || previous.mcp_port != saved.mcp_port
        || previous.mcp_token != saved.mcp_token;
    if let Ok(mut presence) = state.discord.lock() {
        presence.set_enabled(saved.discord_presence);
    }
    if mcp_changed {
        // The page renders the endpoint from settings, so a changed port must
        // move the listener too. Stop waits for the old socket before rebinding.
        let handle = state.mcp.lock().ok().and_then(|mut guard| guard.take());
        if let Some(handle) = handle {
            handle.stop();
        }
        if saved.mcp_enabled {
            start_mcp_inner(&state, app)?;
        }
    }
    Ok(saved)
}

#[tauri::command]
fn java_status(state: State<'_, AppState>) -> Result<Option<String>, String> {
    let store = lock_store(&state)?;
    Ok(install::find_java(21, store.settings.java_path.as_deref())
        .ok()
        .map(|p| p.display().to_string()))
}

#[tauri::command]
async fn export_pack(
    app: AppHandle,
    state: State<'_, AppState>,
    profile_id: String,
    format: String,
    path: String,
    include_configs: Option<bool>,
) -> Result<String, String> {
    let profile = {
        let store = lock_store(&state)?;
        store
            .profile(&profile_id)
            .cloned()
            .ok_or("profile not found")?
    };
    let instance = mc::instance_dir(&state.dir, &profile);
    let target = std::path::PathBuf::from(&path);
    let result = packs::export_pack(
        &state.http,
        &profile,
        &instance,
        &format,
        &target,
        include_configs.unwrap_or(true),
    )
    .await?;
    let _ = app.emit("packs-changed", ());
    Ok(result.display().to_string())
}

#[tauri::command]
async fn import_pack(
    app: AppHandle,
    state: State<'_, AppState>,
    path: String,
    name: Option<String>,
) -> Result<Profile, String> {
    let dir = state.dir.clone();
    let store_handle = state.store.clone();
    let pack_path = PathBuf::from(path);

    // A NoRisk export can be several gigabytes and thousands of files. Keep the
    // whole extraction, scan and instance rename on one blocking thread; running
    // it in the command itself froze the launcher before it could report
    // anything. A panic in the zip/scanner code is also contained here instead
    // of taking the window down.
    let profile = tokio::task::spawn_blocking(move || -> Result<Profile, String> {
        let temp_id = new_id();
        let temp_instance = mc::instance_dir_named(&dir, &temp_id);
        std::fs::create_dir_all(&temp_instance)
            .map_err(|e| format!("cannot create instance dir: {e}"))?;
        let mut pack = match packs::import_pack(&pack_path, &temp_instance) {
            Ok(pack) => pack,
            Err(error) => {
                // A dropped zip that is not a pack must not leave an empty
                // instance behind; the global drop handler tries this parser
                // for every zip.
                let _ = std::fs::remove_dir_all(&temp_instance);
                return Err(error);
            }
        };

        // Imported packs can contain hand-added jars. Scan them before the
        // profile is created so an infected override never reaches the launch
        // button. Do it before taking the store lock.
        let scan = antimalware::scan_directory(&temp_instance.join("mods"), &temp_instance);
        let removed = scan
            .iter()
            .filter(|result| result.removed)
            .map(|result| scanned_file_key(&result.file_name))
            .collect::<HashSet<_>>();
        if !removed.is_empty() {
            pack.mods.retain(|entry| {
                entry
                    .file_name
                    .as_deref()
                    .map(|file| !removed.contains(file))
                    .unwrap_or(true)
            });
        }

        let mut store = store_handle
            .lock()
            .map_err(|_| "state lock poisoned".to_string())?;
        let profile_name = name.unwrap_or_else(|| pack.name.clone());
        let used: HashSet<String> = store
            .profiles
            .iter()
            .map(|item| item.folder.to_lowercase())
            .filter(|folder| !folder.is_empty())
            .collect();
        let folder = unique_profile_folder(&profile_name, &temp_id, &used);
        if folder != temp_id {
            let target = mc::instance_dir_named(&dir, &folder);
            if let Err(error) = std::fs::rename(&temp_instance, &target) {
                let _ = std::fs::remove_dir_all(&temp_instance);
                return Err(format!("cannot name the instance folder: {error}"));
            }
        }
        let profile = Profile {
            id: temp_id.clone(),
            folder,
            name: profile_name,
            loader: pack.loader.clone(),
            loader_version: pack.loader_version.clone(),
            minecraft: pack.minecraft.clone(),
            memory_mb: store.settings.memory_mb,
            jvm_args: String::new(),
            game_dir: None,
            java_path: None,
            preset_id: None,
            icon: None,
            pinned: false,
            created: now(),
            last_played: None,
            playtime_seconds: 0,
            mods: pack.mods.clone(),
            running: false,
            installed: false,
            ignored_preflight_errors: 0,
            ignored_preflight_signature: String::new(),
        };
        store.profiles.push(profile.clone());
        if store.active_profile.is_none() {
            store.active_profile = Some(profile.id.clone());
        }
        store
            .save(&dir)
            .map_err(|e| format!("cannot save launcher state: {e}"))?;
        Ok(profile)
    })
    .await
    .map_err(|error| format!("pack import failed: {error}"))??;

    let _ = app.emit("packs-changed", ());
    Ok(profile)
}

/// The newest launcher-captured log. It also contains crashes that never reach
/// Minecraft's own latest.log, so it is preferred over any other file in logs/.
fn latest_log_path(logs: &Path) -> Option<PathBuf> {
    let mut newest: Option<(bool, std::time::SystemTime, PathBuf)> = None;
    if let Ok(entries) = std::fs::read_dir(logs) {
        for entry in entries.flatten() {
            if let Ok(meta) = entry.metadata() {
                if !meta.is_file() {
                    continue;
                }
                let is_launcher = entry.file_name().to_string_lossy().starts_with("launcher-");
                let modified = meta.modified().unwrap_or(std::time::UNIX_EPOCH);
                let better = match newest.as_ref() {
                    None => true,
                    Some((best_launcher, best_time, _)) => {
                        (is_launcher, modified) > (*best_launcher, *best_time)
                    }
                };
                if better {
                    newest = Some((is_launcher, modified, entry.path()));
                }
            }
        }
    }
    newest.map(|(_, _, path)| path)
}

fn latest_crash_report(instance: &Path) -> Option<PathBuf> {
    let dir = instance.join("crash-reports");
    let mut newest: Option<(std::time::SystemTime, PathBuf)> = None;
    for entry in std::fs::read_dir(dir).ok()?.flatten() {
        let path = entry.path();
        if path.extension().and_then(|ext| ext.to_str()) != Some("txt") {
            continue;
        }
        let modified = entry
            .metadata()
            .ok()
            .and_then(|meta| meta.modified().ok())
            .unwrap_or(std::time::UNIX_EPOCH);
        if newest
            .as_ref()
            .map(|(best, _)| modified > *best)
            .unwrap_or(true)
        {
            newest = Some((modified, path));
        }
    }
    newest.map(|(_, path)| path)
}

/// Reads only the tail of a log. Logs can grow to many MB and the log window
/// polls them every 1.5s, so loading a whole file would waste memory.
fn read_tail_text(path: &Path, max_bytes: u64, max_lines: usize) -> Result<String, String> {
    use std::io::{Read, Seek, SeekFrom};
    let mut file = std::fs::File::open(path).map_err(|e| format!("cannot read log: {e}"))?;
    let length = file.metadata().map(|meta| meta.len()).unwrap_or(0);
    let start = length.saturating_sub(max_bytes);
    if start > 0 {
        file.seek(SeekFrom::Start(start))
            .map_err(|e| format!("cannot read log: {e}"))?;
    }
    let mut buffer = Vec::with_capacity(max_bytes as usize);
    file.take(max_bytes)
        .read_to_end(&mut buffer)
        .map_err(|e| format!("cannot read log: {e}"))?;
    let text = String::from_utf8_lossy(&buffer);
    let mut lines: Vec<&str> = text.lines().collect();
    // when we started mid-file the first line is usually partial
    if start > 0 && lines.len() > 1 {
        lines.remove(0);
    }
    let first = lines.len().saturating_sub(max_lines);
    Ok(lines[first..].join("\n"))
}

fn last_lines(text: &str, count: usize) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let first = lines.len().saturating_sub(count);
    lines[first..].join("\n")
}

#[tauri::command]
fn read_log(state: State<'_, AppState>, profile_id: String) -> Result<String, String> {
    let profile = lock_store(&state)?
        .profile(&profile_id)
        .cloned()
        .ok_or("profile not found")?;
    let logs = mc::instance_dir(&state.dir, &profile).join("logs");
    let Some(path) = latest_log_path(&logs) else {
        return Ok(String::new());
    };
    read_tail_text(&path, 256 * 1024, 400)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CrashInfo {
    profile_id: String,
    run_id: Option<String>,
    name: String,
    code: Option<i32>,
    reason: String,
    details: Vec<String>,
    log_tail: String,
    log_file: Option<String>,
    crash_report: Option<String>,
}

/// Drops the absolute jar path from a Fabric error line; it is noise in a
/// dialog and often longer than the useful message.
fn tidy_crash_line(line: &str) -> String {
    let line = line.trim();
    if let Some(start) = line.rfind(" (") {
        if line[start..].contains(".jar") {
            return line[..start].to_string();
        }
    }
    line.to_string()
}

fn incompatible_details(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let useful = line.contains("Remove mod")
            || line.contains("Replace mod")
            || line.contains("is incompatible with")
            || line.contains("yet a conflicting")
            || line.contains("requires")
            || line.contains("A potential solution")
            || line.contains("Missing or unsupported")
            || line.contains("incompatible mod set")
            || line.contains("conflicts with");
        if useful {
            let clean = tidy_crash_line(line);
            if !out.contains(&clean) {
                out.push(clean);
            }
        }
        if out.len() >= 5 {
            break;
        }
    }
    out
}

/// Turns a Minecraft/loader log into a short, human reason plus the lines that
/// name the actual problem. This is what the crash dialog puts above the log.
fn diagnose_crash(log: &str, report: &str) -> (String, Vec<String>) {
    let combined = if report.is_empty() {
        log.to_string()
    } else if log.is_empty() {
        report.to_string()
    } else {
        format!("{log}\n{report}")
    };
    if combined.trim().is_empty() {
        return (
            "Minecraft exited before writing a log".into(),
            vec!["Open the profile's logs folder for any file Java managed to write.".into()],
        );
    }

    if let Some(start) = combined
        .find("Incompatible mods found!")
        .or_else(|| combined.find("Duplicate mods found!"))
        .or_else(|| combined.find("Mod resolution encountered"))
        .or_else(|| combined.find("Mod loading has failed"))
    {
        let details = incompatible_details(&combined[start..]);
        return (
            if combined[start..].starts_with("Duplicate mods") {
                "Duplicate mods".into()
            } else {
                "Incompatible mods".into()
            },
            if details.is_empty() {
                vec![
                    "The loader stopped before Minecraft started; the log below names the mod."
                        .into(),
                ]
            } else {
                details
            },
        );
    }

    if combined.contains("OutOfMemoryError") || combined.contains("Java heap space") {
        return (
            "Out of memory".into(),
            vec![
                "Minecraft ran out of memory.".into(),
                "Raise this profile's memory in its settings, or close other apps first.".into(),
            ],
        );
    }

    if combined.contains("Failed to locate library") || combined.contains("UnsatisfiedLinkError") {
        return (
            "A native library is missing".into(),
            vec![
                "LWJGL (graphics/audio) could not load one of its native libraries.".into(),
                "Run Install on this profile, then launch again.".into(),
            ],
        );
    }

    if combined.contains("GLFW error")
        || combined.contains("Failed to create window")
        || combined.contains("Pixel format not accelerated")
        || combined.contains("Could not initialize class org.lwjgl")
    {
        return (
            "The game could not open a window".into(),
            vec![
                "The graphics driver or OpenGL setup rejected the window.".into(),
                "Check the GPU driver, or try launching without a second display.".into(),
            ],
        );
    }

    if let Some(description) = combined
        .lines()
        .find_map(|line| line.trim().strip_prefix("Description: "))
    {
        let mut details = vec![format!("While {description}")];
        if let Some(exception) = combined.lines().find(|line| {
            let line = line.trim();
            line.contains("Exception") || line.starts_with("java.lang.")
        }) {
            details.push(tidy_crash_line(exception));
        }
        return ("Minecraft crashed".into(), details);
    }

    let fallback = combined.lines().rev().find(|line| {
        let line = line.trim();
        !line.is_empty()
            && (line.contains("Exception") || line.contains("ERROR") || line.contains("Caused by"))
    });
    match fallback {
        Some(line) => (
            "Minecraft exited unexpectedly".into(),
            vec![tidy_crash_line(line)],
        ),
        None => (
            "Minecraft exited unexpectedly".into(),
            vec!["The log below has the last output before it closed.".into()],
        ),
    }
}

#[tauri::command]
fn crash_info(
    state: State<'_, AppState>,
    profile_id: String,
    run_id: Option<String>,
) -> Result<CrashInfo, String> {
    let profile = lock_store(&state)?.profile(&profile_id).cloned();
    let name = profile
        .as_ref()
        .map(|profile| profile.name.clone())
        .unwrap_or_else(|| "Minecraft".into());
    let run = run_id.as_ref().and_then(|id| {
        state
            .session
            .lock()
            .ok()
            .and_then(|session| session.iter().find(|entry| &entry.run_id == id).cloned())
    });
    let code = run.as_ref().and_then(|entry| entry.code).or_else(|| {
        state.session.lock().ok().and_then(|session| {
            session
                .iter()
                .rev()
                .find(|entry| entry.profile_id == profile_id)
                .and_then(|entry| entry.code)
        })
    });
    let instance = profile
        .as_ref()
        .map(|profile| mc::instance_dir(&state.dir, profile))
        .unwrap_or_else(|| mc::instance_dir_named(&state.dir, &profile_id));
    let log_path = run
        .as_ref()
        .and_then(|entry| entry.log_file.as_deref())
        .map(PathBuf::from)
        .filter(|path| path.exists())
        .or_else(|| latest_log_path(&instance.join("logs")));
    let log = log_path
        .as_ref()
        .map(|path| read_tail_text(path, 1024 * 1024, 400).unwrap_or_default())
        .unwrap_or_default();
    let report_path = latest_crash_report(&instance);
    let report = report_path
        .as_ref()
        .map(|path| {
            if std::fs::metadata(path)
                .map(|meta| meta.len() <= 1_000_000)
                .unwrap_or(false)
            {
                std::fs::read_to_string(path).unwrap_or_default()
            } else {
                read_tail_text(path, 512 * 1024, 400).unwrap_or_default()
            }
        })
        .unwrap_or_default();
    let (reason, details) = diagnose_crash(&log, &report);
    let log_tail = if log.is_empty() {
        last_lines(&report, 160)
    } else {
        last_lines(&log, 160)
    };
    Ok(CrashInfo {
        profile_id,
        run_id,
        name,
        code,
        reason,
        details,
        log_tail,
        log_file: log_path.map(|path| path.display().to_string()),
        crash_report: report_path.map(|path| path.display().to_string()),
    })
}

#[derive(Deserialize)]
struct MclogsResponse {
    #[serde(default)]
    success: bool,
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    error: Option<String>,
}

/// The public upload must not leak a session token that some launchers put in
/// their command line. Keep the marker, replace the value.
fn redact_log(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for line in text.lines() {
        let mut line = line.to_string();
        for marker in [
            "--accessToken ",
            "--accessToken=",
            "-Dauth_access_token=",
            "-DaccessToken=",
            "auth_session=",
            "Authorization: Bearer ",
            "\"accessToken\":\"",
        ] {
            let mut search_from = 0usize;
            while let Some(relative) = line[search_from..].find(marker) {
                let start = search_from + relative;
                let value_start = start + marker.len();
                let quote = marker.ends_with('"');
                let end = line[value_start..]
                    .find(|c: char| c.is_whitespace() || (quote && c == '"'))
                    .map(|offset| value_start + offset)
                    .unwrap_or(line.len());
                if end <= value_start {
                    search_from = value_start;
                    continue;
                }
                line.replace_range(value_start..end, "<redacted>");
                // Continue after the replacement. Searching from the marker
                // again would match the marker in the redacted line forever.
                search_from = value_start + "<redacted>".len();
            }
        }
        out.push_str(&line);
        out.push('\n');
    }
    out
}

/// Uploads the newest launcher log (or one specific run) to mclo.gs and returns
/// the public URL. This is the same service Prism and nrc use for support logs.
#[tauri::command]
async fn upload_log(
    state: State<'_, AppState>,
    profile_id: String,
    run_id: Option<String>,
) -> Result<String, String> {
    let profile = lock_store(&state)?
        .profile(&profile_id)
        .cloned()
        .ok_or("profile not found")?;
    let instance = mc::instance_dir(&state.dir, &profile);
    let run_path = run_id.as_ref().and_then(|id| {
        let session = state.session.lock().ok()?;
        session
            .iter()
            .find(|entry| &entry.run_id == id)
            .and_then(|entry| entry.log_file.clone())
            .map(PathBuf::from)
    });
    let path = run_path
        .filter(|path| path.exists())
        .or_else(|| latest_log_path(&instance.join("logs")))
        .ok_or("There is no log to upload yet")?;
    let text = redact_log(&read_tail_text(&path, 1024 * 1024, 5000)?);
    let response = state
        .http
        .post("https://api.mclo.gs/1/log")
        .form(&[("content", text)])
        .send()
        .await
        .map_err(|e| format!("mclo.gs is unreachable: {e}"))?;
    let status = response.status();
    let body = response.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(format!("mclo.gs returned {status}"));
    }
    let parsed: MclogsResponse = serde_json::from_str(&body)
        .map_err(|e| format!("mclo.gs returned unexpected data: {e}"))?;
    if !parsed.success {
        return Err(parsed
            .error
            .unwrap_or_else(|| "mclo.gs rejected the log".into()));
    }
    parsed
        .url
        .ok_or_else(|| "mclo.gs did not return a URL".into())
}

#[tauri::command]
fn profile_snapshots(
    state: State<'_, AppState>,
    profile_id: String,
) -> Result<Vec<ProfileSnapshot>, String> {
    let store = lock_store(&state)?;
    Ok(store.snapshots_for(&profile_id))
}

/// Rolls a profile's mod list back to a snapshot. Downloadable jars introduced
/// after the snapshot are removed so the next launch fetches the old set; local
/// and imported jars are parked in `.snapshot-trash` so their exact file can be
/// restored without copying hundreds of megabytes into every snapshot.
#[tauri::command]
fn rollback_snapshot(
    state: State<'_, AppState>,
    profile_id: String,
    snapshot_id: String,
) -> Result<Profile, String> {
    let mut store = lock_store(&state)?;
    let snapshot = store
        .snapshots
        .iter()
        .find(|snapshot| snapshot.id == snapshot_id && snapshot.profile_id == profile_id)
        .cloned()
        .ok_or("snapshot not found")?;
    let current = store
        .profile(&profile_id)
        .cloned()
        .ok_or("profile not found")?;
    if current.running {
        return Err("Stop the game before rolling this profile back".into());
    }
    store.snapshot_profile(&profile_id, "Before rollback");
    let mods_dir = mc::instance_dir(&state.dir, &current).join("mods");
    let keep: HashSet<String> = snapshot
        .mods
        .iter()
        .filter_map(|entry| entry.file_name.clone())
        .collect();
    for entry in current.mods.iter() {
        let Some(file) = entry.file_name.as_deref().filter(|file| !file.is_empty()) else {
            continue;
        };
        // A file that existed before but was replaced by another build must be
        // re-downloaded; keeping the newer jar while restoring old metadata
        // would silently run the wrong version.
        let old = snapshot
            .mods
            .iter()
            .find(|candidate| candidate.file_name.as_deref() == Some(file));
        if keep.contains(file)
            && old
                .map(|old| old.version_id == entry.version_id)
                .unwrap_or(false)
        {
            continue;
        }
        park_or_remove_jar(
            &mods_dir,
            file,
            &entry.source,
            entry.version_id.as_deref().unwrap_or(&entry.id),
        );
    }
    // Restore the on-disk enabled state as well as the metadata. A jar that was
    // disabled after the snapshot would otherwise stay `.jar.disabled` while the
    // restored entry says it is enabled.
    for entry in &snapshot.mods {
        let Some(file) = entry.file_name.as_deref().filter(|file| !file.is_empty()) else {
            continue;
        };
        let path = mods_dir.join(file);
        let disabled = mods_dir.join(format!("{file}.disabled"));
        if entry.enabled {
            if !path.exists() && disabled.exists() {
                let _ = std::fs::rename(&disabled, &path);
            }
            let _ = std::fs::remove_file(&disabled);
        } else if path.exists() && !disabled.exists() {
            let _ = std::fs::rename(&path, &disabled);
        }
        if !path.exists() && !disabled.exists() {
            let _ = restore_parked_jar(
                &mods_dir,
                file,
                entry.enabled,
                entry.version_id.as_deref().unwrap_or(&entry.id),
            );
        }
    }
    let profile = store.profile_mut(&profile_id).ok_or("profile not found")?;
    profile.mods = snapshot.mods;
    profile.installed = false;
    let result = profile.clone();
    save_store(&state, &store)?;
    Ok(result)
}

#[tauri::command]
fn session_instances(state: State<'_, AppState>) -> Result<Vec<SessionInstance>, String> {
    let mut list = state.session.lock().map_err(|_| "lock poisoned")?.clone();
    let live: HashMap<String, u32> = state
        .running
        .lock()
        .map(|running| running.clone())
        .unwrap_or_default();
    for entry in list.iter_mut() {
        entry.running = live.get(&entry.profile_id).copied() == Some(entry.pid);
        if entry.running {
            entry.ended = None;
            entry.code = None;
            entry.stopped = false;
        }
    }
    list.sort_by(|a, b| b.started.cmp(&a.started));
    Ok(list)
}

/// The log of one specific launch (the latest per profile is `read_log`). This
/// keeps an old crash readable after the profile has been relaunched.
#[tauri::command]
fn session_log(state: State<'_, AppState>, run_id: String) -> Result<String, String> {
    let path = state
        .session
        .lock()
        .map_err(|_| "lock poisoned")?
        .iter()
        .find(|entry| entry.run_id == run_id)
        .and_then(|entry| entry.log_file.clone())
        .ok_or_else(|| "instance not found".to_string())?;
    let path = PathBuf::from(path);
    if !path.exists() {
        return Ok(String::new());
    }
    read_tail_text(&path, 256 * 1024, 400)
}

/// True when the process was started by an AppImage runtime. The runtime puts
/// its own libraries and desktop files in front of every child, which makes
/// host programs such as `xdg-open` load the bundled GTK and fail silently.
#[cfg(target_os = "linux")]
fn running_from_appimage() -> bool {
    std::env::var_os("APPDIR").is_some() || std::env::var_os("APPIMAGE").is_some()
}

/// The file manager belonging to the current desktop, tried before the generic
/// xdg-open helpers. On Cinnamon (the owner's desktop) this is Nemo.
#[cfg(target_os = "linux")]
fn host_file_manager() -> Option<&'static str> {
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    let session = std::env::var("DESKTOP_SESSION").unwrap_or_default();
    let desktop = format!("{desktop} {session}").to_ascii_lowercase();
    if desktop.contains("cinnamon") {
        Some("nemo")
    } else if desktop.contains("gnome") || desktop.contains("unity") {
        Some("nautilus")
    } else if desktop.contains("kde") || desktop.contains("plasma") {
        Some("dolphin")
    } else if desktop.contains("xfce") {
        Some("thunar")
    } else if desktop.contains("mate") {
        Some("caja")
    } else if desktop.contains("lxde") || desktop.contains("lxqt") {
        Some("pcmanfm")
    } else {
        None
    }
}

/// Strip every reference to the mounted AppImage from a child process. The
/// values are inherited by `xdg-open` and the file manager it starts, and a
/// host binary loading the bundled GTK/GLib stack is what makes the folder
/// buttons do nothing.
#[cfg(target_os = "linux")]
fn scrub_appimage_env(command: &mut std::process::Command) {
    const APPIMAGE_KEYS: &[&str] = &[
        "LD_LIBRARY_PATH",
        "LD_PRELOAD",
        "LD_LIBRARY_PATH_ORIG",
        "GIO_MODULE_DIR",
        "GIO_EXTRA_MODULES",
        "GI_TYPELIB_PATH",
        "GSETTINGS_SCHEMA_DIR",
        "GTK_PATH",
        "GTK_THEME",
        "GDK_BACKEND",
        "QT_PLUGIN_PATH",
        "QT_QPA_PLATFORM_PLUGIN_PATH",
        "PYTHONHOME",
        "PYTHONPATH",
        "APPDIR",
        "APPIMAGE",
        "OWD",
        "ARGV0",
    ];
    for key in APPIMAGE_KEYS {
        command.env_remove(key);
    }
    let appdir = std::env::var_os("APPDIR").map(PathBuf::from);
    for key in ["PATH", "XDG_DATA_DIRS", "XDG_CONFIG_DIRS"] {
        let Some(value) = std::env::var_os(key) else {
            continue;
        };
        let mut paths: Vec<PathBuf> = std::env::split_paths(&value)
            .filter(|path| {
                !appdir
                    .as_ref()
                    .is_some_and(|dir| path.starts_with(dir))
                    && !path.to_string_lossy().contains("/.mount_")
            })
            .collect();
        if paths.is_empty() {
            paths.push(PathBuf::from(match key {
                "PATH" => "/usr/local/bin:/usr/bin:/bin",
                "XDG_DATA_DIRS" => "/usr/local/share:/usr/share",
                _ => "/etc/xdg",
            }));
        }
        if let Ok(joined) = std::env::join_paths(paths) {
            command.env(key, joined);
        }
    }
}

/// Open a link or folder from an AppImage through a host program that is not
/// inside the mounted image. The desktop's own file manager goes first for
/// folders; generic handlers follow in the same order as the opener crate.
#[cfg(target_os = "linux")]
fn open_from_appimage(target: &str, directory: bool) -> Result<(), String> {
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    let host_program = |name: &str| -> Option<PathBuf> {
        ["/usr/bin", "/bin", "/usr/local/bin"]
            .iter()
            .map(|dir| Path::new(dir).join(name))
            .find(|path| path.is_file())
    };

    let preferred = if directory { host_file_manager() } else { None };
    let mut launchers: Vec<(&str, &[&str])> = Vec::new();
    if let Some(manager) = preferred {
        launchers.push((manager, &[]));
    }
    launchers.extend([
        ("xdg-open", &[][..]),
        ("gio", &["open"][..]),
        ("kde-open6", &[][..]),
        ("kde-open5", &[][..]),
        ("kde-open", &[][..]),
        ("gnome-open", &[][..]),
    ]);
    if directory {
        for manager in ["nemo", "nautilus", "thunar", "dolphin", "pcmanfm", "caja"] {
            if Some(manager) != preferred {
                launchers.push((manager, &[]));
            }
        }
    }

    let mut failures = Vec::new();
    for (name, args) in launchers {
        let Some(program) = host_program(name) else {
            continue;
        };
        let mut command = Command::new(program);
        command
            .args(args)
            .arg(target)
            .current_dir("/")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        scrub_appimage_env(&mut command);
        match command.spawn() {
            Ok(mut child) => {
                // Give an immediately failing launcher time to return, then
                // try the next one. A launcher still running has been handed
                // off to the desktop and must not be started twice.
                let deadline = Instant::now() + Duration::from_millis(350);
                loop {
                    match child.try_wait() {
                        Ok(Some(status)) if status.success() => return Ok(()),
                        Ok(Some(status)) => {
                            failures.push(format!("{name}: exited with {status}"));
                            break;
                        }
                        Ok(None) if Instant::now() < deadline => {
                            std::thread::sleep(Duration::from_millis(20));
                        }
                        Ok(None) => {
                            std::thread::spawn(move || {
                                let _ = child.wait();
                            });
                            return Ok(());
                        }
                        Err(error) => {
                            failures.push(format!("{name}: {error}"));
                            break;
                        }
                    }
                }
            }
            Err(error) => failures.push(format!("{name}: {error}")),
        }
    }

    Err(format!(
        "could not open {}: {}",
        if directory { "the folder" } else { "the link" },
        if failures.is_empty() {
            "no system opener was found".to_string()
        } else {
            failures.join("; ")
        }
    ))
}

fn open_link(app: &AppHandle, url: &str) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    if running_from_appimage() {
        return open_from_appimage(url, false);
    }
    use tauri_plugin_opener::OpenerExt;
    app.opener()
        .open_url(url.to_string(), None::<&str>)
        .map_err(|e| format!("could not open link: {e}"))
}

fn open_folder(app: &AppHandle, path: &Path) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    if running_from_appimage() {
        return open_from_appimage(&path.to_string_lossy(), true);
    }
    use tauri_plugin_opener::OpenerExt;
    app.opener()
        .open_path(path.to_string_lossy().to_string(), None::<&str>)
        .map_err(|e| format!("could not open the folder: {e}"))
}

#[tauri::command]
fn open_url(app: AppHandle, url: String) -> Result<(), String> {
    open_link(&app, &url)
}

#[tauri::command]
fn open_hosting(app: AppHandle, service: String) -> Result<(), String> {
    let (label, url) = match service.as_str() {
        "exaroton" => ("Exaroton", "https://exaroton.com/servers"),
        _ => ("Aternos", "https://aternos.org/go/"),
    };
    let window_label = format!("hosting-{service}");
    if let Some(existing) = app.get_webview_window(&window_label) {
        let _ = existing.set_focus();
        return Ok(());
    }
    let parsed: tauri::Url = url
        .parse()
        .map_err(|e| format!("invalid hosting url: {e}"))?;
    // Webview windows must be created on the main thread; building one from a
    // command thread panics and takes the whole launcher down.
    let app_handle = app.clone();
    let title = format!("Weave Launcher - {label}");
    app.run_on_main_thread(move || {
        if app_handle.get_webview_window(&window_label).is_some() {
            return;
        }
        let result = tauri::WebviewWindowBuilder::new(
            &app_handle,
            window_label.clone(),
            tauri::WebviewUrl::External(parsed),
        )
        .title(title)
        .inner_size(1180.0, 820.0)
        .build();
        if let Err(error) = result {
            eprintln!("could not open the hosting panel: {error}");
        }
    })
    .map_err(|e| format!("could not open the hosting panel: {e}"))
}

/// Opens the game log for a profile in its own window. The window label carries
/// the profile id so the frontend can tell which instance it is showing.
#[tauri::command]
fn open_log_window(app: AppHandle, profile_id: String) -> Result<(), String> {
    let window_label = format!("logs-{profile_id}");
    if let Some(existing) = app.get_webview_window(&window_label) {
        let _ = existing.set_focus();
        return Ok(());
    }
    let title = {
        let state = app.state::<AppState>();
        let store = lock_store(&state)?;
        let name = store
            .profile(&profile_id)
            .map(|p| p.name.clone())
            .unwrap_or_else(|| "Instance".into());
        format!("Logs - {name}")
    };
    let app_handle = app.clone();
    let label = window_label.clone();
    app.run_on_main_thread(move || {
        if app_handle.get_webview_window(&label).is_some() {
            return;
        }
        let result = tauri::WebviewWindowBuilder::new(
            &app_handle,
            label.clone(),
            tauri::WebviewUrl::App("index.html".into()),
        )
        .title(title)
        .inner_size(920.0, 640.0)
        .min_inner_size(520.0, 320.0)
        .decorations(false)
        .build();
        if let Err(error) = result {
            eprintln!("could not open the logs window: {error}");
        }
    })
    .map_err(|e| format!("could not open the logs window: {e}"))
}

/// Opens the nrc-style Instances window: every game launched since this session
/// with its status and a live log pane.
#[tauri::command]
fn open_instances_window(app: AppHandle) -> Result<(), String> {
    let window_label = "instances";
    if let Some(existing) = app.get_webview_window(window_label) {
        let _ = existing.set_focus();
        return Ok(());
    }
    let app_handle = app.clone();
    app.run_on_main_thread(move || {
        if app_handle.get_webview_window(window_label).is_some() {
            return;
        }
        let result = tauri::WebviewWindowBuilder::new(
            &app_handle,
            window_label,
            tauri::WebviewUrl::App("index.html".into()),
        )
        .title("Instances")
        .inner_size(1000.0, 680.0)
        .min_inner_size(700.0, 420.0)
        .decorations(false)
        .build();
        if let Err(error) = result {
            eprintln!("could not open the instances window: {error}");
        }
    })
    .map_err(|e| format!("could not open the instances window: {e}"))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct InstanceEntry {
    name: String,
    size: u64,
    modified: i64,
    directory: bool,
}

fn instance_folder(
    state: &AppState,
    profile_id: &str,
    kind: &str,
) -> Result<std::path::PathBuf, String> {
    let profile = lock_store(state)?
        .profile(profile_id)
        .cloned()
        .ok_or("profile not found")?;
    let instance = mc::instance_dir(&state.dir, &profile);
    if kind == "instance" {
        return Ok(instance);
    }
    let folder = match kind {
        "resourcepacks" => "resourcepacks",
        "shaderpacks" => "shaderpacks",
        "worlds" => "saves",
        "screenshots" => "screenshots",
        "logs" => "logs",
        other => return Err(format!("unknown instance folder: {other}")),
    };
    Ok(instance.join(folder))
}

/// Lists the files a profile already has on disk (resource packs, worlds, logs…)
/// so the detail view can show the real instance contents.
#[tauri::command]
fn list_instance(
    state: State<'_, AppState>,
    profile_id: String,
    kind: String,
) -> Result<Vec<InstanceEntry>, String> {
    let dir = instance_folder(&state, &profile_id, &kind)?;
    let mut entries = Vec::new();
    if let Ok(read) = std::fs::read_dir(&dir) {
        for entry in read.flatten() {
            let meta = match entry.metadata() {
                Ok(meta) => meta,
                Err(_) => continue,
            };
            let modified = meta
                .modified()
                .ok()
                .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_millis() as i64)
                .unwrap_or(0);
            entries.push(InstanceEntry {
                name: entry.file_name().to_string_lossy().to_string(),
                size: meta.len(),
                modified,
                directory: meta.is_dir(),
            });
        }
    }
    entries.sort_by(|a, b| b.modified.cmp(&a.modified));
    Ok(entries)
}

#[tauri::command]
fn open_instance_folder(
    app: AppHandle,
    state: State<'_, AppState>,
    profile_id: String,
    kind: String,
) -> Result<(), String> {
    let dir = instance_folder(&state, &profile_id, &kind)?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("cannot create the folder: {e}"))?;
    open_folder(&app, &dir)
}

fn start_mcp_inner(state: &AppState, app: AppHandle) -> Result<u16, String> {
    let (port, token, enabled) = {
        let store = lock_store(state)?;
        (
            store.settings.mcp_port,
            store.settings.mcp_token.clone(),
            store.settings.mcp_enabled,
        )
    };
    if !enabled {
        return Err("MCP server is disabled in Settings".into());
    }
    let mut guard = state.mcp.lock().map_err(|_| "lock poisoned")?;
    if guard.is_some() {
        return Ok(port);
    }
    // the MCP thread needs its own small runtime for the Modrinth calls it makes
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .map_err(|e| format!("cannot start MCP runtime: {e}"))?;
    let shared = Arc::new(mcp::McpShared {
        dir: state.dir.clone(),
        http: state.http.clone(),
        store: state.store.clone(),
        rt: runtime.handle().clone(),
        app,
    });
    let handle = mcp::start(shared, port, token, runtime)?;
    *guard = Some(handle);
    Ok(port)
}

#[tauri::command]
fn mcp_status(state: State<'_, AppState>) -> Result<serde_json::Value, String> {
    let store = lock_store(&state)?;
    let running = state.mcp.lock().map(|g| g.is_some()).unwrap_or(false);
    Ok(serde_json::json!({
        "running": running,
        "enabled": store.settings.mcp_enabled,
        "port": store.settings.mcp_port,
        "url": format!("http://127.0.0.1:{}/mcp", store.settings.mcp_port),
        "token": store.settings.mcp_token,
        "tools": mcp::tool_count(),
    }))
}

#[tauri::command]
fn mcp_toggle(
    app: AppHandle,
    state: State<'_, AppState>,
    enabled: bool,
) -> Result<serde_json::Value, String> {
    {
        let mut store = lock_store(&state)?;
        store.settings.mcp_enabled = enabled;
        save_store(&state, &store)?;
    }
    if enabled {
        start_mcp_inner(&state, app)?;
    } else {
        let handle = state.mcp.lock().ok().and_then(|mut guard| guard.take());
        if let Some(handle) = handle {
            handle.stop();
        }
    }
    mcp_status(state)
}

#[tauri::command]
async fn curseforge_search(
    state: State<'_, AppState>,
    query: String,
    loader: String,
    minecraft: String,
    offset: u64,
) -> Result<modrinth::SearchPage, String> {
    let key = {
        let store = lock_store(&state)?;
        curseforge::key(store.settings.curseforge_api_key.as_deref())
    };
    curseforge::search(&state.http, &key, &query, &loader, &minecraft, offset, 20).await
}

#[tauri::command]
async fn curseforge_files(
    state: State<'_, AppState>,
    project: String,
    loader: String,
    minecraft: String,
) -> Result<Vec<modrinth::ModVersion>, String> {
    let key = {
        let store = lock_store(&state)?;
        curseforge::key(store.settings.curseforge_api_key.as_deref())
    };
    // Older entries store the page slug; the CF API only understands ids.
    let project_id = if project.chars().all(|c| c.is_ascii_digit()) {
        project
    } else {
        curseforge::project_by_slug(&state.http, &key, &project)
            .await?
            .map(|hit| hit.project_id)
            .ok_or_else(|| format!("CurseForge project '{project}' not found"))?
    };
    curseforge::files(&state.http, &key, &project_id, &loader, &minecraft).await
}

#[tauri::command]
async fn loader_versions(
    state: State<'_, AppState>,
    loader: String,
    minecraft: String,
) -> Result<Vec<String>, String> {
    if loader != "fabric" {
        return Ok(Vec::new());
    }
    #[derive(Deserialize)]
    struct LoaderInfo {
        version: String,
        #[serde(default)]
        stable: bool,
    }
    #[derive(Deserialize)]
    struct Entry {
        loader: LoaderInfo,
    }
    let url = format!("https://meta.fabricmc.net/v2/versions/loader/{minecraft}");
    let entries: Vec<Entry> = state
        .http
        .get(&url)
        .send()
        .await
        .map_err(|e| format!("cannot list Fabric loaders: {e}"))?
        .json()
        .await
        .map_err(|e| format!("Fabric returned unexpected data: {e}"))?;
    Ok(entries
        .into_iter()
        .map(|entry| {
            if entry.loader.stable {
                entry.loader.version
            } else {
                format!("{}-beta", entry.loader.version)
            }
        })
        .take(30)
        .collect())
}

/// Fills in missing mod icons from Modrinth/CurseForge so lists can show them.
#[tauri::command]
async fn refresh_mod_icons(
    state: State<'_, AppState>,
    profile_id: String,
) -> Result<Profile, String> {
    use futures_util::StreamExt;
    let (mods, cf_key) = {
        let store = lock_store(&state)?;
        let profile = store.profile(&profile_id).ok_or("profile not found")?;
        (
            profile.mods.clone(),
            curseforge::key(store.settings.curseforge_api_key.as_deref()),
        )
    };
    if mods.iter().all(|entry| entry.icon.is_some()) {
        return lock_store(&state)?
            .profile(&profile_id)
            .cloned()
            .ok_or("profile not found".into());
    }

    let http = state.http.clone();
    let icons = futures_util::stream::iter(mods.into_iter().map(|entry| {
        let http = http.clone();
        let cf_key = cf_key.clone();
        async move {
            if entry.icon.is_some() {
                return (entry.id, entry.icon);
            }
            let Some(slug) = entry.slug.clone().filter(|slug| !slug.is_empty()) else {
                return (entry.id, None);
            };
            let icon = if entry.source == "curseforge" {
                // legacy entries may hold a page slug; look up its numeric id first
                match cf_project_id(&http, &cf_key, &entry).await {
                    Some(id) => curseforge::project(&http, &cf_key, &id)
                        .await
                        .ok()
                        .and_then(|hit| hit.icon_url),
                    None => None,
                }
            } else {
                modrinth::project(&http, &slug)
                    .await
                    .ok()
                    .and_then(|hit| hit.icon_url)
            };
            (entry.id, icon)
        }
    }))
    .buffer_unordered(4)
    .collect::<Vec<_>>()
    .await;

    let mut store = lock_store(&state)?;
    let profile = store.profile_mut(&profile_id).ok_or("profile not found")?;
    for (id, icon) in icons {
        if icon.is_none() {
            continue;
        }
        if let Some(entry) = profile.mods.iter_mut().find(|entry| entry.id == id) {
            entry.icon = icon;
        }
    }
    let updated = profile.clone();
    save_store(&state, &store)?;
    Ok(updated)
}

#[tauri::command]
async fn curseforge_check(state: State<'_, AppState>) -> Result<String, String> {
    let key = {
        let store = lock_store(&state)?;
        curseforge::key(store.settings.curseforge_api_key.as_deref())
    };
    curseforge::check(&state.http, &key).await
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SystemMemory {
    total_mb: u32,
    available_mb: u32,
    max_mb: u32,
    recommended_mb: u32,
}

/// The most heap an MCP request may configure. It is the smaller of "total RAM
/// minus 2 GB" and "free RAM minus 2 GB", so a machine that is already busy
/// cannot be pushed into swap by an assistant. The UI slider keeps its own
/// (total-RAM) maximum.
pub(crate) fn memory_ceiling_mb() -> u32 {
    let memory = system_memory();
    let free = if memory.available_mb == 0 {
        memory.max_mb
    } else {
        memory.available_mb.saturating_sub(2048).max(1024)
    };
    memory.max_mb.min(free).max(1024)
}

#[tauri::command]
fn system_memory() -> SystemMemory {
    fn read_kb(key: &str) -> u64 {
        std::fs::read_to_string("/proc/meminfo")
            .ok()
            .and_then(|text| {
                text.lines()
                    .find(|line| line.starts_with(key))
                    .and_then(|line| line.split_whitespace().nth(1).map(|v| v.to_string()))
            })
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(0)
    }
    let total = (read_kb("MemTotal:") / 1024) as u32;
    let available = (read_kb("MemAvailable:") / 1024) as u32;
    let total = if total == 0 { 8192 } else { total };
    // Never let a profile eat the whole machine: keep 2 GB for the OS.
    let max = total.saturating_sub(2048).max(2048);
    let recommended = ((total / 2) / 512 * 512).clamp(2048, max.min(8192));
    SystemMemory {
        total_mb: total,
        available_mb: available,
        max_mb: max,
        recommended_mb: recommended,
    }
}

#[tauri::command]
fn copy_preset(state: State<'_, AppState>, id: String) -> Result<Preset, String> {
    let mut store = lock_store(&state)?;
    let source = store
        .presets
        .iter()
        .find(|p| p.id == id)
        .cloned()
        .ok_or("preset not found")?;
    let mut copy = source;
    copy.id = new_id();
    copy.source = "user".into();
    copy.name = format!("{} (copy)", copy.name);
    copy.updated = now();
    store.presets.push(copy.clone());
    save_store(&state, &store)?;
    Ok(copy)
}

/// Resolves a mod entry's numeric CurseForge project id, looking it up when only
/// a page slug is stored.
async fn cf_project_id(http: &reqwest::Client, key: &str, entry: &ProfileMod) -> Option<String> {
    let project = entry
        .slug
        .clone()
        .filter(|slug| !slug.is_empty())
        .or_else(|| entry.url.as_deref().and_then(curseforge::slug_from_url))?;
    if project.chars().all(|c| c.is_ascii_digit()) {
        return Some(project);
    }
    curseforge::project_by_slug(http, key, &project)
        .await
        .ok()?
        .map(|hit| hit.project_id)
}

async fn newest_cf_version(
    http: &reqwest::Client,
    key: &str,
    entry: &ProfileMod,
    loader: &str,
    mc: &str,
) -> Option<modrinth::ModVersion> {
    let project_id = cf_project_id(http, key, entry).await?;
    curseforge::files(http, key, &project_id, loader, mc)
        .await
        .ok()?
        .into_iter()
        .next()
}

/// Downloads the chosen build's jar before touching the profile, then removes
/// the previous jar. A failed download leaves the old build usable.
pub(crate) async fn install_mod_build(
    http: &reqwest::Client,
    mods_dir: &std::path::Path,
    previous: Option<&str>,
    previous_source: Option<&str>,
    previous_key: Option<&str>,
    build: &modrinth::ModVersion,
    name: &str,
) -> Result<String, String> {
    let file = build
        .file
        .clone()
        .ok_or_else(|| format!("{name}: this build has no downloadable file"))?;
    tokio::fs::create_dir_all(mods_dir)
        .await
        .map_err(|e| format!("cannot create mods dir: {e}"))?;
    let dest = mods_dir.join(&file.filename);
    if !dest.exists() {
        mc::install::download_to(http, &file.url, &dest, file.sha1.as_deref())
            .await
            .map_err(|e| format!("{name}: download failed: {e}"))?;
    }
    // Scan before the profile points at this jar. A confirmed malware hit is
    // quarantined and the install fails with the findings instead of silently
    // leaving an infected jar in the instance. An explicitly restored jar is
    // trusted by name + size and does not get re-quarantined.
    let instance = mods_dir.parent().unwrap_or(mods_dir);
    let trusted = std::fs::metadata(&dest)
        .map(|metadata| antimalware::is_trusted(instance, &file.filename, metadata.len()))
        .unwrap_or(false);
    let scan = if trusted {
        None
    } else {
        let scan_path = dest.clone();
        tokio::task::spawn_blocking(move || antimalware::scan_jar(&scan_path))
            .await
            .ok()
            .and_then(|result| result.ok())
    };
    if let Some(result) = scan.filter(|result| result.verdict == "malicious") {
        let moved = antimalware::quarantine_jar(&dest, instance).is_some();
        let findings = result
            .findings
            .iter()
            .take(3)
            .map(|finding| finding.title.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        return Err(format!(
            "Security scan blocked {}: {}{}",
            file.filename,
            findings,
            if moved { " (quarantined)" } else { "" }
        ));
    }
    if let Some(old) = previous {
        if old != file.filename.as_str() {
            let path = mods_dir.join(old);
            if path.exists() {
                if matches!(previous_source, Some("local" | "url")) {
                    // Rollback can restore a hand-added jar; downloading the old
                    // build again is not possible for a local file.
                    park_or_remove_jar(
                        mods_dir,
                        old,
                        previous_source.unwrap_or("local"),
                        previous_key.unwrap_or(old),
                    );
                } else {
                    let _ = tokio::fs::remove_file(&path).await;
                }
            }
        }
    }
    Ok(file.filename)
}

fn commit_mod_build(
    state: &AppState,
    profile_id: &str,
    mod_id: &str,
    build: &modrinth::ModVersion,
    file_name: String,
    reason: &str,
) -> Result<Profile, String> {
    let mut store = lock_store(state)?;
    store.snapshot_profile(profile_id, reason);
    let profile = store.profile_mut(profile_id).ok_or("profile not found")?;
    if let Some(target) = profile.mods.iter_mut().find(|m| m.id == mod_id) {
        target.version_id = Some(build.id.clone());
        target.version = Some(build.version_number.clone());
        target.file_name = Some(file_name);
    }
    let result = profile.clone();
    save_store(state, &store)?;
    Ok(result)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ModUpdate {
    mod_id: String,
    name: String,
    current: Option<String>,
    latest: String,
    version_id: String,
}

/// Checks every mod in a profile against its newest compatible build. Four
/// requests at a time keeps the network busy without hammering the machine.
#[tauri::command]
async fn check_mod_updates(
    state: State<'_, AppState>,
    profile_id: String,
) -> Result<Vec<ModUpdate>, String> {
    use futures_util::StreamExt;
    let (profile, cf_key) = {
        let store = lock_store(&state)?;
        let profile = store
            .profile(&profile_id)
            .cloned()
            .ok_or("profile not found")?;
        (
            profile,
            curseforge::key(store.settings.curseforge_api_key.as_deref()),
        )
    };
    if profile.loader == "vanilla" {
        return Ok(Vec::new());
    }
    let http = state.http.clone();
    let entries: Vec<ProfileMod> = profile
        .mods
        .iter()
        // Preset mods stay on the builds the preset was tested with.
        .filter(|entry| entry.enabled && entry.source != "local" && !entry.from_preset)
        .cloned()
        .collect();
    let updates: Vec<ModUpdate> = futures_util::stream::iter(entries.into_iter().map(|entry| {
        let http = http.clone();
        let cf_key = cf_key.clone();
        let loader = profile.loader.clone();
        let mc = profile.minecraft.clone();
        async move {
            let newest = if entry.source == "curseforge" {
                newest_cf_version(&http, &cf_key, &entry, &loader, &mc).await
            } else {
                let slug = entry.slug.clone().filter(|slug| !slug.is_empty())?;
                // filtered endpoint: much smaller response than every build ever.
                // Prefer releases the same way update_mod's best_version does, so
                // the badge can always be installed by the Update button.
                let list = modrinth::versions_for(&http, &slug, &loader, &mc)
                    .await
                    .ok()?;
                let candidate = list
                    .iter()
                    .find(|v| v.version_type == "release")
                    .cloned()
                    .or_else(|| list.first().cloned())?;
                // never offer a build older than the one already installed
                // (a newer beta would otherwise look like an "update" to an
                // older release, and a mod pinned outside this MC version would
                // offer a downgrade)
                let current = match entry.version_id.as_ref() {
                    Some(id) => match list.iter().find(|v| &v.id == id) {
                        Some(found) => Some(found.clone()),
                        // installed build is not even listed for this target
                        None => modrinth::version_by_id(&http, id).await.ok(),
                    },
                    None => None,
                };
                if let Some(current) = current {
                    if current.date_published >= candidate.date_published {
                        return None;
                    }
                }
                Some(candidate)
            };
            let newest = newest?;
            if entry.version_id.as_deref() == Some(newest.id.as_str()) {
                return None;
            }
            Some(ModUpdate {
                mod_id: entry.id,
                name: entry.name,
                current: entry.version,
                latest: newest.version_number,
                version_id: newest.id,
            })
        }
    }))
    .buffer_unordered(4)
    .filter_map(|item| async move { item })
    .collect()
    .await;
    Ok(updates)
}

/// Moves a mod to its newest compatible build, downloading it right away so the
/// instance does not run a jar that no longer matches its metadata.
#[tauri::command]
async fn update_mod(
    app: AppHandle,
    state: State<'_, AppState>,
    profile_id: String,
    mod_id: String,
) -> Result<Profile, String> {
    let (entry, loader, mc, cf_key, mods_dir) = {
        let store = lock_store(&state)?;
        let profile = store.profile(&profile_id).ok_or("profile not found")?;
        require_mod_capable(profile)?;
        let entry = profile
            .mods
            .iter()
            .find(|m| m.id == mod_id)
            .cloned()
            .ok_or("mod not found")?;
        (
            entry,
            profile.loader.clone(),
            profile.minecraft.clone(),
            curseforge::key(store.settings.curseforge_api_key.as_deref()),
            mc::instance_dir(&state.dir, profile).join("mods"),
        )
    };
    let newest = if entry.source == "curseforge" {
        newest_cf_version(&state.http, &cf_key, &entry, &loader, &mc)
            .await
            .ok_or("no CurseForge build for this version")?
    } else {
        let slug = entry
            .slug
            .clone()
            .filter(|slug| !slug.is_empty())
            .ok_or("this mod has no project attached")?;
        modrinth::best_version(&state.http, &slug, &loader, &mc)
            .await?
            .ok_or("no compatible build for this version")?
    };
    // The newest release can still be older than an installed beta or a build
    // pinned for another target; do not silently downgrade.
    if entry.source == "curseforge" {
        if let Some(current_id) = entry.version_id.as_deref() {
            if let Some(project_id) = cf_project_id(&state.http, &cf_key, &entry).await {
                if let Ok(list) =
                    curseforge::files(&state.http, &cf_key, &project_id, &loader, &mc).await
                {
                    if let Some(current) = list.iter().find(|build| build.id == current_id) {
                        if current.date_published >= newest.date_published {
                            return Err("this mod is already on its newest compatible build".into());
                        }
                    }
                }
            }
        }
    } else if let Some(current_id) = entry.version_id.as_deref() {
        if let Ok(current) = modrinth::version_by_id(&state.http, current_id).await {
            if current.date_published >= newest.date_published {
                return Err("this mod is already on its newest compatible build".into());
            }
        }
    }
    let file_name = install_mod_build(
        &state.http,
        &mods_dir,
        entry.file_name.as_deref(),
        Some(entry.source.as_str()),
        entry.version_id.as_deref(),
        &newest,
        &entry.name,
    )
    .await?;
    let result = commit_mod_build(
        &state,
        &profile_id,
        &mod_id,
        &newest,
        file_name,
        &format!("Updated {} to {}", entry.name, newest.version_number),
    )?;
    let _ = app.emit("state-changed", ());
    Ok(result)
}

#[tauri::command]
async fn set_mod_version(
    app: AppHandle,
    state: State<'_, AppState>,
    profile_id: String,
    mod_id: String,
    version_id: String,
) -> Result<Profile, String> {
    let (entry, loader, mc, cf_key, mods_dir) = {
        let store = lock_store(&state)?;
        let profile = store.profile(&profile_id).ok_or("profile not found")?;
        require_mod_capable(profile)?;
        let entry = profile
            .mods
            .iter()
            .find(|m| m.id == mod_id)
            .cloned()
            .ok_or("mod not found")?;
        (
            entry,
            profile.loader.clone(),
            profile.minecraft.clone(),
            curseforge::key(store.settings.curseforge_api_key.as_deref()),
            mc::instance_dir(&state.dir, profile).join("mods"),
        )
    };
    // CurseForge file ids are numeric and live in a different endpoint; using
    // the Modrinth lookup there fails or pins an unrelated build.
    let version = if entry.source == "curseforge" {
        let project_id = cf_project_id(&state.http, &cf_key, &entry)
            .await
            .ok_or("this mod has no CurseForge project attached")?;
        curseforge::files(&state.http, &cf_key, &project_id, &loader, &mc)
            .await?
            .into_iter()
            .find(|build| build.id == version_id)
            .ok_or("that CurseForge build is not available for this profile")?
    } else {
        modrinth::version_by_id(&state.http, &version_id).await?
    };
    let file_name = install_mod_build(
        &state.http,
        &mods_dir,
        entry.file_name.as_deref(),
        Some(entry.source.as_str()),
        entry.version_id.as_deref(),
        &version,
        &entry.name,
    )
    .await?;
    let updated = commit_mod_build(
        &state,
        &profile_id,
        &mod_id,
        &version,
        file_name,
        &format!("Changed {} to {}", entry.name, version.version_number),
    )?;
    let _ = app.emit("state-changed", ());
    Ok(updated)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SkinData {
    bytes: Vec<u8>,
}

/// Returns the raw skin PNG for an account (cached on disk) so the UI can render the
/// real player instead of a placeholder.
#[tauri::command]
async fn skin_texture(
    state: State<'_, AppState>,
    account_id: String,
) -> Result<Option<SkinData>, String> {
    let account = {
        let store = lock_store(&state)?;
        store.account(&account_id).cloned()
    };
    let Some(account) = account else {
        return Ok(None);
    };
    let Some(url) = account.skin_url.clone() else {
        return Ok(None);
    };
    let cache = state
        .dir
        .join("skins")
        .join(format!("{}.png", account.uuid));
    if let Ok(bytes) = std::fs::read(&cache) {
        if !bytes.is_empty() {
            return Ok(Some(SkinData { bytes }));
        }
    }
    let response = state
        .http
        .get(&url)
        .send()
        .await
        .map_err(|e| format!("cannot download skin: {e}"))?;
    if !response.status().is_success() {
        return Ok(None);
    }
    let bytes = response
        .bytes()
        .await
        .map_err(|e| format!("cannot read skin: {e}"))?
        .to_vec();
    if let Some(parent) = cache.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(&cache, &bytes);
    Ok(Some(SkinData { bytes }))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SkinFile {
    bytes: Vec<u8>,
    width: u32,
    height: u32,
}

/// Reads the IHDR width/height without decoding the whole PNG. The UI needs the
/// dimensions before it can accept a file, and a skin is small enough that the
/// bytes can travel over IPC for the preview.
fn png_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() < 24 || &bytes[..8] != b"\x89PNG\r\n\x1a\n" {
        return None;
    }
    let width = u32::from_be_bytes(bytes[16..20].try_into().ok()?);
    let height = u32::from_be_bytes(bytes[20..24].try_into().ok()?);
    Some((width, height))
}

/// Reads the active skin URL from the Minecraft profile. Mojang assigns a new
/// content URL after an upload; a transient failure must not lose the upload.
async fn fetch_skin_url(http: &reqwest::Client, token: &str) -> Option<String> {
    let response = http
        .get("https://api.minecraftservices.com/minecraft/profile")
        .bearer_auth(token)
        .send()
        .await
        .ok()?;
    if !response.status().is_success() {
        return None;
    }
    let profile: serde_json::Value = response.json().await.unwrap_or_default();
    profile["skins"]
        .as_array()
        .and_then(|skins| {
            skins
                .iter()
                .find(|skin| skin["state"].as_str() == Some("ACTIVE"))
                .or_else(|| skins.first())
        })
        .and_then(|skin| skin["url"].as_str().map(str::to_string))
}

#[tauri::command]
fn read_skin_file(path: String) -> Result<SkinFile, String> {
    let bytes = std::fs::read(&path).map_err(|error| format!("cannot read that file: {error}"))?;
    if bytes.len() > 4 * 1024 * 1024 {
        return Err("That file is too large to be a skin (4 MB max).".into());
    }
    let (width, height) = png_dimensions(&bytes).ok_or("That file is not a PNG image.")?;
    if width != 64 || (height != 64 && height != 32) {
        return Err(format!(
            "Skins must be 64×64 pixels (this one is {width}×{height})."
        ));
    }
    Ok(SkinFile {
        bytes,
        width,
        height,
    })
}

/// Saves refreshed account tokens back into the store. The skin URL is passed
/// separately so a token rotation is persisted even when the profile lookup
/// that follows it fails.
fn persist_account_tokens(
    store: &Arc<Mutex<Store>>,
    dir: &Path,
    account: &Account,
    skin_url: Option<String>,
) -> Result<(), String> {
    let mut guard = store.lock().map_err(|_| "state lock poisoned")?;
    if let Some(existing) = guard.accounts.iter_mut().find(|a| a.id == account.id) {
        let mut updated = account.clone();
        updated.skin_url = skin_url;
        *existing = updated;
    }
    guard
        .save(dir)
        .map_err(|e| format!("cannot save launcher state: {e}"))
}

/// Uploads a PNG skin for an account. Shared by the Tauri command and the MCP
/// server so both take exactly the same validation and token path.
pub(crate) async fn upload_account_skin(
    app: &AppHandle,
    dir: &Path,
    http: &reqwest::Client,
    store: &Arc<Mutex<Store>>,
    account_id: &str,
    path: &str,
    slim: bool,
) -> Result<(), String> {
    let account = {
        let store = store.lock().map_err(|_| "state lock poisoned")?;
        store.account(account_id).cloned()
    }
    .ok_or("account not found")?;
    if account.kind != "msa" {
        return Err("Sign in with a Microsoft account to upload a skin.".into());
    }
    let size = std::fs::metadata(path)
        .map_err(|error| format!("cannot read that file: {error}"))?
        .len();
    if size > 4 * 1024 * 1024 {
        return Err("That file is too large to be a skin (4 MB max).".into());
    }
    let bytes = std::fs::read(path).map_err(|error| format!("cannot read that file: {error}"))?;
    let (width, height) = png_dimensions(&bytes).ok_or("That file is not a PNG image.")?;
    if width != 64 || (height != 64 && height != 32) {
        return Err(format!(
            "Minecraft skins must be 64×64 pixels (this one is {width}×{height})."
        ));
    }

    let fresh = auth::ensure_fresh(http, &account).await?;
    // Persist rotated Microsoft tokens before any fallible network step.
    persist_account_tokens(store, dir, &fresh, account.skin_url.clone())?;
    let token = fresh
        .access_token
        .clone()
        .ok_or("This account has no Minecraft session, sign in again.")?;
    let part = reqwest::multipart::Part::bytes(bytes)
        .file_name("skin.png")
        .mime_str("image/png")
        .map_err(|error| format!("cannot prepare the upload: {error}"))?;
    let form = reqwest::multipart::Form::new()
        .text("variant", if slim { "slim" } else { "classic" })
        .part("file", part);
    let response = http
        .put("https://api.minecraftservices.com/minecraft/profile/skins")
        .bearer_auth(&token)
        .multipart(form)
        .send()
        .await
        .map_err(|error| format!("Skin upload failed: {error}"))?;
    if !response.status().is_success() {
        let status = response.status();
        let body = response.text().await.unwrap_or_default();
        let body = body.trim();
        let detail = if body.is_empty() {
            String::new()
        } else {
            format!(": {}", body.chars().take(240).collect::<String>())
        };
        return Err(format!("Minecraft rejected the skin ({status}){detail}"));
    }

    // The PUT has no body, so ask the profile for the freshly assigned texture.
    // One retry covers the short propagation delay; if both fail, keep the old
    // URL instead of dropping a skin that is already live.
    let mut new_skin_url = fetch_skin_url(http, &token).await;
    if new_skin_url.is_none() {
        tokio::time::sleep(std::time::Duration::from_millis(700)).await;
        new_skin_url = fetch_skin_url(http, &token).await;
    }
    let resolved_skin_url = new_skin_url.or_else(|| account.skin_url.clone());
    persist_account_tokens(store, dir, &fresh, resolved_skin_url)?;
    let cache = dir.join("skins").join(format!("{}.png", account.uuid));
    let _ = std::fs::remove_file(cache);
    let _ = app.emit("state-changed", ());
    Ok(())
}

/// Re-reads the Mojang profile so a skin changed on minecraft.net (or another
/// launcher) appears here without signing out. Returns whether the texture URL
/// changed (the cached PNG is dropped in that case).
pub(crate) async fn refresh_account_skin(
    http: &reqwest::Client,
    dir: &Path,
    store: &Arc<Mutex<Store>>,
    account_id: &str,
) -> Result<bool, String> {
    let account = {
        let store = store.lock().map_err(|_| "state lock poisoned")?;
        store.account(account_id).cloned()
    }
    .ok_or("account not found")?;
    if account.kind != "msa" {
        return Ok(false);
    }
    let fresh = auth::ensure_fresh(http, &account).await?;
    // The refresh token can rotate on expiry; store it even if the profile
    // lookup below fails, or the next launch would demand a sign-in again.
    persist_account_tokens(store, dir, &fresh, account.skin_url.clone())?;
    let Some(token) = fresh.access_token.clone() else {
        return Ok(false);
    };
    let Some(url) = fetch_skin_url(http, &token).await else {
        return Ok(false);
    };
    let changed = account.skin_url.as_deref() != Some(url.as_str());
    persist_account_tokens(store, dir, &fresh, Some(url))?;
    if changed {
        let cache = dir.join("skins").join(format!("{}.png", account.uuid));
        let _ = std::fs::remove_file(cache);
    }
    Ok(changed)
}

#[tauri::command]
async fn save_player_skin(
    app: AppHandle,
    state: State<'_, AppState>,
    account_id: String,
    path: String,
    slim: bool,
) -> Result<(), String> {
    upload_account_skin(
        &app,
        &state.dir,
        &state.http,
        &state.store,
        &account_id,
        &path,
        slim,
    )
    .await
}

/// Re-reads the Mojang profile so a skin changed on minecraft.net (or another
/// launcher) appears here without signing out.
#[tauri::command]
async fn refresh_skin(state: State<'_, AppState>, account_id: String) -> Result<(), String> {
    refresh_account_skin(&state.http, &state.dir, &state.store, &account_id).await?;
    Ok(())
}

#[tauri::command]
fn mcp_rotate_token(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<serde_json::Value, String> {
    let token = {
        let mut store = lock_store(&state)?;
        store.settings.mcp_token = new_id().replace('-', "") + &new_id().replace('-', "");
        store.settings.mcp_token.truncate(32);
        save_store(&state, &store)?;
        store.settings.mcp_token.clone()
    };
    // A running server picks up the new token without dropping its socket;
    // only a stopped server is started here.
    let running = {
        let guard = state.mcp.lock().map_err(|_| "lock poisoned")?;
        match guard.as_ref() {
            Some(handle) => {
                handle.set_token(token);
                true
            }
            None => false,
        }
    };
    let enabled = lock_store(&state)
        .map(|store| store.settings.mcp_enabled)
        .unwrap_or(false);
    if enabled && !running {
        start_mcp_inner(&state, app)?;
    }
    mcp_status(state)
}

#[tauri::command]
fn mcp_instructions(state: State<'_, AppState>) -> Result<String, String> {
    let store = lock_store(&state)?;
    let url = format!("http://127.0.0.1:{}/mcp", store.settings.mcp_port);
    let token = store.settings.mcp_token.clone();
    drop(store);
    // Built from the tool table so the copied instructions can never list a
    // tool the server no longer has.
    let nl = '\n';
    let mut message = String::new();
    message.push_str(&format!(
        "Add this as an MCP server (streamable HTTP / JSON-RPC 2.0).{nl}{nl}"
    ));
    message.push_str(&format!("Endpoint: {url}{nl}"));
    message.push_str(&format!("Authorization header: Bearer {token}{nl}"));
    message.push_str(&format!("Content-Type: application/json{nl}{nl}"));
    let (tool_count, tools) = mcp::tools_overview();
    message.push_str(&format!(
        "{tool_count} tools (call tools/list for the full input schemas):{nl}{tools}{nl}{nl}"
    ));
    message.push_str("Launching and stopping the game stay manual in the launcher window.");
    message.push(nl);
    message.push(nl);
    message.push_str("Example:");
    message.push(nl);
    message.push_str(&format!(
        r#"curl -s {url} -H 'Authorization: Bearer {token}' -H 'Content-Type: application/json' -d '{{"jsonrpc":"2.0","id":1,"method":"tools/list"}}'"#
    ));
    message.push(nl);
    Ok(message)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let dir = store::data_dir();
    let _ = std::fs::create_dir_all(&dir);
    let http = reqwest::Client::builder()
        .user_agent(format!(
            "WeaveLauncher/{}",
            env!("CARGO_PKG_VERSION")
        ))
        .timeout(std::time::Duration::from_secs(60))
        .build()
        .unwrap_or_else(|_| reqwest::Client::new());

    let state = AppState {
        store: Arc::new(Mutex::new(Store::load(&dir))),
        dir,
        http,
        manifest: Mutex::new(None),
        mcp: Mutex::new(None),
        running: Mutex::new(HashMap::new()),
        session: Mutex::new(Vec::new()),
        discord: Mutex::new(discord::Discord::default()),
        stopping: Mutex::new(HashMap::new()),
    };

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .manage(state)
        .setup(|app| {
            let handle = app.handle().clone();
            let state = handle.state::<AppState>();
            let enabled = state
                .store
                .lock()
                .map(|store| store.settings.mcp_enabled)
                .unwrap_or(false);
            if enabled {
                let _ = start_mcp_inner(&state, handle.clone());
            }
            let discord_enabled = state
                .store
                .lock()
                .map(|store| store.settings.discord_presence)
                .unwrap_or(true);
            if let Ok(mut presence) = state.discord.lock() {
                presence.set_enabled(discord_enabled);
            }
            // Discord usually starts after the launcher (or restarts while it
            // runs). This slow tick keeps the presence alive and reconnects;
            // it does nothing when Discord is closed.
            let presence_handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                let mut ticker = tokio::time::interval(std::time::Duration::from_secs(20));
                loop {
                    ticker.tick().await;
                    let state = presence_handle.state::<AppState>();
                    // Ends the borrow at the semicolon, before `state` drops.
                    // A forced re-send repairs a Discord restart with no UI change.
                    let _ = state.discord.lock().map(|mut presence| presence.refresh());
                }
            });
            Ok(())
        })
        // App commands are not window-scoped by Tauri. The remote hosting panels
        // must not be able to invoke any of them, so every command from a
        // hosting-* webview is rejected here.
        .invoke_handler(move |invoke: tauri::ipc::Invoke<tauri::Wry>| {
            if invoke.message.webview().label().starts_with("hosting-") {
                return false;
            }
            let handler: fn(tauri::ipc::Invoke<tauri::Wry>) -> bool = tauri::generate_handler![
                bootstrap,
                set_presence,
                save_profile,
                create_profile,
                delete_profile,
                set_active_profile,
                set_active_account,
                save_preset,
                delete_preset,
                preset_diff,
                refresh_preset,
                apply_preset,
                export_preset,
                import_preset,
                search_mods,
                mod_versions,
                search_packs,
                pack_versions,
                scan_profile_mods,
                quarantined_mods,
                restore_quarantined_mod,
                add_mod,
                add_mod_version,
                add_mod_latest,
                install_pack_latest,
                install_pack_version,
                duplicate_profile,
                check_mod_updates,
                update_mod,
                remove_mod,
                toggle_mod,
                install_profile,
                launch_profile,
                stop_profile,
                msa_begin,
                msa_poll,
                add_offline_account,
                remove_account,
                add_server,
                remove_server,
                ping_servers,
                save_settings,
                java_status,
                export_pack,
                import_pack,
                read_log,
                crash_info,
                session_instances,
                session_log,
                open_url,
                open_hosting,
                open_log_window,
                open_instances_window,
                list_instance,
                open_instance_folder,
                mcp_status,
                mcp_toggle,
                mcp_rotate_token,
                mcp_instructions,
                system_memory,
                copy_preset,
                set_mod_version,
                skin_texture,
                curseforge_search,
                curseforge_files,
                curseforge_check,
                loader_versions,
                refresh_mod_icons,
                sync_local_mods,
                import_local_mods,
                import_resource,
                preflight_profile,
                fix_preflight,
                profile_snapshots,
                rollback_snapshot,
                upload_log,
                ignore_preflight,
                add_preset_mod,
                remove_preset_mod,
                read_skin_file,
                save_player_skin,
                refresh_skin
            ];
            handler(invoke)
        })
        .run(tauri::generate_context!())
        .expect("error while running Weave Launcher");
}

#[cfg(test)]
mod tests {
    use super::{
        diagnose_crash, park_or_remove_jar, png_dimensions, required_dependency_specs,
        restore_parked_jar,
    };
    use crate::modrinth::{ModDependency, ModVersion};

    /// A command that exists but is missing from `generate_handler!` is
    /// unreachable from the webview, and the compiler cannot see that mistake.
    fn version_with_dependencies(dependencies: Vec<ModDependency>) -> ModVersion {
        ModVersion {
            id: "root".into(),
            project_id: "root-project".into(),
            name: "Root".into(),
            version_number: "1.0".into(),
            version_type: "release".into(),
            loaders: vec!["fabric".into()],
            game_versions: vec!["1.21.1".into()],
            date_published: String::new(),
            file: None,
            dependencies,
            required_projects: Vec::new(),
            required_versions: Vec::new(),
        }
    }

    #[test]
    fn required_dependency_specs_keep_a_pinned_build_and_drop_optional_ones() {
        let build = version_with_dependencies(vec![
            ModDependency {
                project_id: Some("sodium-project".into()),
                version_id: Some("sodium-build".into()),
                dependency_type: "required".into(),
            },
            ModDependency {
                project_id: Some("optional-project".into()),
                version_id: None,
                dependency_type: "optional".into(),
            },
        ]);
        let specs = required_dependency_specs(&build, "modrinth");
        assert_eq!(specs.len(), 1);
        assert_eq!(specs[0].project.as_deref(), Some("sodium-project"));
        assert_eq!(specs[0].version.as_deref(), Some("sodium-build"));
    }

    #[test]
    fn older_dependency_payloads_still_use_flat_lists() {
        let mut build = version_with_dependencies(Vec::new());
        build.required_projects = vec!["fabric-api".into()];
        build.required_versions = vec!["api-build".into()];
        let specs = required_dependency_specs(&build, "modrinth");
        assert_eq!(specs.len(), 2);
        assert_eq!(specs[0].project.as_deref(), Some("fabric-api"));
        assert_eq!(specs[1].version.as_deref(), Some("api-build"));
    }

    #[test]
    fn png_header_gives_skin_dimensions() {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"\x89PNG\r\n\x1a\n");
        bytes.extend_from_slice(&[0, 0, 0, 13]);
        bytes.extend_from_slice(b"IHDR");
        bytes.extend_from_slice(&64u32.to_be_bytes());
        bytes.extend_from_slice(&64u32.to_be_bytes());
        bytes.extend_from_slice(&[8, 6, 0, 0, 0]);
        assert_eq!(png_dimensions(&bytes), Some((64, 64)));
        assert_eq!(png_dimensions(b"not a png"), None);
        assert_eq!(png_dimensions(&bytes[..20]), None);
    }

    #[test]
    fn every_frontend_invoke_is_registered() {
        let api = include_str!("../../src/api.ts");
        let source = include_str!("lib.rs");
        let start = source.find("generate_handler![").expect("handler list");
        let end = source[start..].find("];").expect("handler list end") + start;
        let block = &source[start..end];
        let tokens: Vec<&str> = block
            .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .collect();
        let mut checked = 0usize;
        for line in api.lines() {
            let Some(position) = line.find("invoke") else {
                continue;
            };
            let rest = &line[position..];
            let Some(open) = rest.find('"') else {
                continue;
            };
            let Some(close) = rest[open + 1..].find('"') else {
                continue;
            };
            let name = &rest[open + 1..open + 1 + close];
            if name.is_empty() || name.contains('/') {
                continue;
            }
            assert!(
                tokens.contains(&name),
                "frontend invokes `{name}` but it is not in generate_handler!"
            );
            checked += 1;
        }
        assert!(checked > 40, "only {checked} invoke calls found");
    }

    #[test]
    fn log_upload_redacts_session_tokens() {
        let redacted = super::redact_log(
            "--accessToken abc123\nAuthorization: Bearer xyz789\n{\"accessToken\":\"secret\"}\n-Dauth_access_token=launcher-token\nauth_session=token:session-token\nnormal line",
        );
        assert!(!redacted.contains("abc123"));
        assert!(!redacted.contains("xyz789"));
        assert!(!redacted.contains("secret"));
        assert!(!redacted.contains("launcher-token"));
        assert!(!redacted.contains("session-token"));
        assert!(redacted.contains("normal line"));
        assert!(redacted.contains("<redacted>"));
    }

    #[test]
    fn a_removed_local_jar_can_be_restored_from_the_snapshot_trash() {
        let dir = std::env::temp_dir().join(format!(
            "weave-trash-test-{}",
            uuid::Uuid::new_v4().simple()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("hand-installed.jar"), b"jar").unwrap();
        park_or_remove_jar(&dir, "hand-installed.jar", "local", "v1");
        assert!(!dir.join("hand-installed.jar").exists());
        assert!(restore_parked_jar(&dir, "hand-installed.jar", true, "v1"));
        assert_eq!(
            std::fs::read(dir.join("hand-installed.jar")).unwrap(),
            b"jar"
        );
        std::fs::write(dir.join("hand-installed.jar"), b"newer jar").unwrap();
        park_or_remove_jar(&dir, "hand-installed.jar", "local", "v2");
        assert!(restore_parked_jar(&dir, "hand-installed.jar", true, "v1"));
        assert_eq!(
            std::fs::read(dir.join("hand-installed.jar")).unwrap(),
            b"jar"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn fabric_incompatibility_names_the_mods() {
        let log = r#"
[13:55:27] [main/ERROR]: Incompatible mods found!
net.fabricmc.loader.impl.FormattedException: Some of your mods are incompatible with the game or each other!
A potential solution has been determined, this may resolve your problem:
	 - Remove mod 'More Culling' (moreculling) 1.9.2 (/home/weave/.local/share/weave-launcher/instances/x/mods/moreculling-fabric-26.3-1.9.2.jar).
	 - Replace mod 'Sodium' (sodium) 0.9.2+mc26.3 with any version that is compatible with:
		 - moreculling 1.9.2
"#;
        let (reason, details) = diagnose_crash(log, "");
        assert_eq!(reason, "Incompatible mods");
        assert!(details.iter().any(|line| line.contains("More Culling")));
        assert!(details.iter().any(|line| line.contains("Sodium")));
    }

    #[test]
    fn the_reported_native_crash_is_diagnosed() {
        let log = r#"
[13:51:03] [Render thread/ERROR]: Failed to create window
Caused by: java.lang.UnsatisfiedLinkError: Failed to locate library: liblwjgl.so
	at org.lwjgl.system.Library.loadSystem(Library.java:174)
"#;
        let (reason, details) = diagnose_crash(log, "");
        assert_eq!(reason, "A native library is missing");
        assert!(details.iter().any(|line| line.contains("Install")));
    }

    #[test]
    fn out_of_memory_is_diagnosed() {
        let (reason, _) = diagnose_crash("java.lang.OutOfMemoryError: Java heap space", "");
        assert_eq!(reason, "Out of memory");
    }

    #[test]
    fn crash_report_description_is_used() {
        let report = r#"
---- Minecraft Crash Report ----
Description: Rendering overlay
java.lang.IllegalStateException: broken renderer
"#;
        let (reason, details) = diagnose_crash("", report);
        assert_eq!(reason, "Minecraft crashed");
        assert!(details
            .iter()
            .any(|line| line.contains("Rendering overlay")));
    }

    #[test]
    fn an_empty_log_has_a_clear_message() {
        let (reason, details) = diagnose_crash("", "");
        assert_eq!(reason, "Minecraft exited before writing a log");
        assert!(!details.is_empty());
    }

    #[test]
    fn the_last_error_is_shown_for_an_unknown_crash() {
        let (reason, details) =
            diagnose_crash("Starting\njava.lang.IllegalStateException: boom", "");
        assert_eq!(reason, "Minecraft exited unexpectedly");
        assert!(details[0].contains("boom"));
    }
}
