//! MCP server (JSON-RPC 2.0 over loopback HTTP).
//!
//! The tools are the launcher's own operations, so an assistant can manage a
//! whole setup without the UI: profiles (create/update/duplicate/delete),
//! custom presets (metadata and pinned mods), profile mods, skins and accounts,
//! the server list, settings, and the read-only views.
//!
//! Every mutating tool follows the same rules as the Tauri command it mirrors:
//! it saves `launcher.json` before returning, never edits a built-in
//! (`source == "seed"`) preset, and clamps JVM memory to what the machine can
//! spare. Tools that replace an instance's mods, jars or folder refuse while
//! that instance is running; launching stays manual in the launcher window.

use crate::curseforge;
use crate::mc;
use crate::modrinth;
use crate::store::{
    new_id, now, unique_profile_folder, Account, Preset, PresetMod, Profile, ProfileMod, Server,
    Settings, Store,
};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter};

pub struct McpShared {
    pub dir: PathBuf,
    pub http: reqwest::Client,
    pub store: std::sync::Arc<Mutex<Store>>,
    pub rt: tokio::runtime::Handle,
    pub app: AppHandle,
}

pub struct McpHandle {
    stop: Arc<Mutex<bool>>,
    token: Arc<Mutex<String>>,
    done: std::sync::mpsc::Receiver<()>,
    _runtime: tokio::runtime::Runtime,
}

impl McpHandle {
    /// Rotating the token must not rebind the listener: the old thread polls
    /// every 400 ms, so a stop/start pair raced the socket and could leave MCP
    /// down with EADDRINUSE. Requests read the current token instead.
    pub fn set_token(&self, token: String) {
        if let Ok(mut current) = self.token.lock() {
            *current = token;
        }
    }

    /// Signals the loop and waits for the listener thread to drop its socket,
    /// so an immediate restart can bind the same port. A long tool call can
    /// delay the thread past this wait; the bind retry in `start` covers it.
    pub fn stop(self) {
        if let Ok(mut flag) = self.stop.lock() {
            *flag = true;
        }
        let _ = self
            .done
            .recv_timeout(std::time::Duration::from_secs(2));
    }
}

/// Small helper so tool schemas stay readable. Every tool takes a JSON object;
/// `additionalProperties: false` tells a client a key is unknown, but the
/// handlers still ignore unrecognized keys rather than failing the call.
fn object_schema(properties: Value, required: &[&str]) -> Value {
    let mut schema = serde_json::Map::new();
    schema.insert("type".into(), json!("object"));
    schema.insert("properties".into(), properties);
    if !required.is_empty() {
        schema.insert("required".into(), json!(required));
    }
    schema.insert("additionalProperties".into(), json!(false));
    Value::Object(schema)
}

fn parse_tools(tools: Value) -> Vec<Value> {
    tools.as_array().cloned().unwrap_or_default()
}

fn profile_tools() -> Vec<Value> {
    parse_tools(json!([
        {
            "name": "list_profiles",
            "description": "List every launcher profile with its loader, Minecraft version, memory, preset and mod count.",
            "inputSchema": object_schema(json!({}), &[]),
            "annotations": { "readOnlyHint": true }
        },
        {
            "name": "get_profile",
            "description": "Full details for one profile, including every mod entry (slug, pinned version id and file name).",
            "inputSchema": object_schema(json!({
                "profileId": { "type": "string", "description": "Profile id from list_profiles" },
                "profile": { "type": "string", "description": "Profile name, used when profileId is omitted" }
            }), &[]),
            "annotations": { "readOnlyHint": true }
        },
        {
            "name": "create_profile",
            "description": "Create a launcher profile. Optionally apply a preset so its mods are added immediately. Memory is clamped to what this machine can spare.",
            "inputSchema": object_schema(json!({
                "name": { "type": "string", "description": "Profile name" },
                "loader": { "type": "string", "enum": ["vanilla", "fabric", "neoforge", "weave"], "description": "Defaults to the preset's loader, then fabric" },
                "minecraft": { "type": "string", "description": "Minecraft version, e.g. 1.21.1. Defaults to the preset's version, then 1.21.1" },
                "presetId": { "type": "string", "description": "Preset id or name from list_presets" },
                "memoryMb": { "type": "number", "description": "Allocated RAM in MB (512 minimum, capped to the machine's safe ceiling)" },
                "icon": { "type": "string", "description": "Optional profile icon id" },
                "pinned": { "type": "boolean", "description": "Show the profile first in the grid" }
            }), &["name"])
        },
        {
            "name": "update_profile",
            "description": "Change a profile's name, loader, Minecraft version, memory, JVM arguments, Java path, game directory, icon or pin state. Renaming also moves the instance folder.",
            "inputSchema": object_schema(json!({
                "profileId": { "type": "string" },
                "profile": { "type": "string", "description": "Profile name, used when profileId is omitted" },
                "name": { "type": "string" },
                "loader": { "type": "string", "enum": ["vanilla", "fabric", "neoforge", "weave"] },
                "minecraft": { "type": "string" },
                "memoryMb": { "type": "number" },
                "jvmArgs": { "type": "string", "description": "Extra JVM arguments; empty clears them" },
                "javaPath": { "type": "string", "description": "Java executable; empty clears the override" },
                "gameDir": { "type": "string", "description": "Custom game directory; empty uses the instance folder" },
                "icon": { "type": "string", "description": "Profile icon id; empty clears it" },
                "pinned": { "type": "boolean" }
            }), &[])
        },
        {
            "name": "delete_profile",
            "description": "Delete a profile and its metadata. Pass deleteFiles true to also remove its instance folder (worlds and mods are lost).",
            "inputSchema": object_schema(json!({
                "profileId": { "type": "string" },
                "profile": { "type": "string" },
                "deleteFiles": { "type": "boolean", "description": "Also delete the instance directory. Default false so a mistake never erases a world." }
            }), &[]),
            "annotations": { "destructiveHint": true }
        },
        {
            "name": "duplicate_profile",
            "description": "Copy a profile (its mod list and settings) under a new name. The instance folder is not copied.",
            "inputSchema": object_schema(json!({
                "profileId": { "type": "string" },
                "profile": { "type": "string" },
                "name": { "type": "string", "description": "New profile name; defaults to \"<name> copy\"" }
            }), &[])
        },
        {
            "name": "set_active_profile",
            "description": "Choose which profile the Play page opens and launches by default.",
            "inputSchema": object_schema(json!({
                "profileId": { "type": "string" },
                "profile": { "type": "string" }
            }), &[])
        },
        {
            "name": "add_mod",
            "description": "Add a mod to a profile and pin the build chosen for its loader and Minecraft version (Modrinth by default, CurseForge with source). Dependencies are resolved at install time.",
            "inputSchema": object_schema(json!({
                "profileId": { "type": "string" },
                "profile": { "type": "string", "description": "Profile name; defaults to the active profile" },
                "project": { "type": "string", "description": "Modrinth slug/id or search phrase, or CurseForge slug/project id" },
                "versionId": { "type": "string", "description": "Optional version id (Modrinth) or file id (CurseForge) to pin" },
                "source": { "type": "string", "enum": ["modrinth", "curseforge"], "description": "Defaults to modrinth" }
            }), &["project"])
        },
        {
            "name": "remove_mod",
            "description": "Remove a mod from a profile and delete its jar (hand-added jars are parked for snapshot rollback).",
            "inputSchema": object_schema(json!({
                "profileId": { "type": "string" },
                "profile": { "type": "string" },
                "modId": { "type": "string", "description": "Profile mod entry id from get_profile" },
                "project": { "type": "string", "description": "Modrinth slug or mod name, used when modId is omitted" }
            }), &[])
        },
        {
            "name": "set_mod_version",
            "description": "Download a different build for a mod already on the profile and swap its jar immediately. Refuses while the instance is running.",
            "inputSchema": object_schema(json!({
                "profileId": { "type": "string" },
                "profile": { "type": "string" },
                "modId": { "type": "string" },
                "project": { "type": "string", "description": "Modrinth slug or mod name, used when modId is omitted" },
                "versionId": { "type": "string", "description": "Modrinth version id, or CurseForge file id for a CurseForge mod" }
            }), &["versionId"])
        },
        {
            "name": "list_mod_versions",
            "description": "List installable builds for a mod so a version id can be passed to add_mod, set_mod_version or add_preset_mod. Uses Modrinth by default; set source to curseforge for CurseForge file ids.",
            "inputSchema": object_schema(json!({
                "project": { "type": "string", "description": "Modrinth slug/id, or CurseForge slug/project id" },
                "source": { "type": "string", "enum": ["modrinth", "curseforge"], "description": "Defaults to modrinth" },
                "loader": { "type": "string", "enum": ["vanilla", "fabric", "neoforge", "weave"], "description": "Defaults to the profile's loader, then fabric" },
                "minecraft": { "type": "string", "description": "Defaults to the profile's version, then 1.21.1" },
                "profileId": { "type": "string", "description": "Read loader and version from this profile" },
                "profile": { "type": "string", "description": "Profile name, used when profileId is omitted" }
            }), &["project"]),
            "annotations": { "readOnlyHint": true }
        },

    ]))
}

fn preset_tools() -> Vec<Value> {
    parse_tools(json!([
        {
            "name": "list_presets",
            "description": "List built-in and custom presets with their loader, Minecraft version, source and mod count. Built-in presets are read-only.",
            "inputSchema": object_schema(json!({}), &[]),
            "annotations": { "readOnlyHint": true }
        },
        {
            "name": "get_preset",
            "description": "Full preset details, including every pinned mod entry.",
            "inputSchema": object_schema(json!({
                "presetId": { "type": "string" },
                "preset": { "type": "string", "description": "Preset name, used when presetId is omitted" }
            }), &[]),
            "annotations": { "readOnlyHint": true }
        },
        {
            "name": "create_preset",
            "description": "Create a custom preset. Built-in presets cannot be modified: duplicate one or create a new pack. Optional mods are resolved through Modrinth (or CurseForge, with source set) and pinned; failures are reported in skipped.",
            "inputSchema": object_schema(json!({
                "name": { "type": "string" },
                "loader": { "type": "string", "enum": ["fabric", "neoforge", "weave"], "description": "Defaults to fabric" },
                "minecraft": { "type": "string", "description": "Defaults to 1.21.1" },
                "description": { "type": "string" },
                "id": { "type": "string", "description": "Optional preset id; generated when omitted" },
                "isLatestTarget": { "type": "boolean" },
                "mods": {
                    "type": "array",
                    "description": "Optional mods to add. A string is a Modrinth slug or search phrase.",
                    "items": {
                        "anyOf": [
                            { "type": "string" },
                            {
                                "type": "object",
                                "properties": {
                                    "project": { "type": "string", "description": "Modrinth slug/id, or CurseForge slug/project id" },
                                    "versionId": { "type": "string", "description": "Optional Modrinth version id or CurseForge file id" },
                                    "source": { "type": "string", "enum": ["modrinth", "curseforge"] }
                                },
                                "required": ["project"],
                                "additionalProperties": false
                            }
                        ]
                    }
                }
            }), &["name"])
        },
        {
            "name": "update_preset",
            "description": "Rename or retarget a custom preset. Built-in presets cannot be edited; use duplicate_preset first.",
            "inputSchema": object_schema(json!({
                "presetId": { "type": "string" },
                "preset": { "type": "string" },
                "name": { "type": "string" },
                "loader": { "type": "string", "enum": ["fabric", "neoforge", "weave"] },
                "minecraft": { "type": "string" },
                "description": { "type": "string" },
                "isLatestTarget": { "type": "boolean" }
            }), &[])
        },
        {
            "name": "delete_preset",
            "description": "Delete a custom preset. Profiles that used it keep their mods but lose the preset link.",
            "inputSchema": object_schema(json!({
                "presetId": { "type": "string" },
                "preset": { "type": "string" }
            }), &[]),
            "annotations": { "destructiveHint": true }
        },
        {
            "name": "duplicate_preset",
            "description": "Copy any preset (including a built-in one) into an editable custom preset.",
            "inputSchema": object_schema(json!({
                "presetId": { "type": "string" },
                "preset": { "type": "string" },
                "name": { "type": "string", "description": "Defaults to \"<name> (copy)\"" }
            }), &[])
        },
        {
            "name": "add_preset_mod",
            "description": "Add a pinned mod to a custom preset. Modrinth projects resolve to the newest build for the preset's loader/version unless versionId pins one; CurseForge needs source \"curseforge\" and a numeric project id or page slug.",
            "inputSchema": object_schema(json!({
                "presetId": { "type": "string" },
                "preset": { "type": "string" },
                "project": { "type": "string", "description": "Modrinth slug/id, or CurseForge slug/project id" },
                "versionId": { "type": "string", "description": "Optional Modrinth version id or CurseForge file id" },
                "source": { "type": "string", "enum": ["modrinth", "curseforge"], "description": "Defaults to modrinth" }
            }), &["project"])
        },
        {
            "name": "remove_preset_mod",
            "description": "Remove a mod from a custom preset by name, title or slug.",
            "inputSchema": object_schema(json!({
                "presetId": { "type": "string" },
                "preset": { "type": "string" },
                "name": { "type": "string" }
            }), &["name"])
        },
        {
            "name": "apply_preset",
            "description": "Apply a preset to a profile: replaces its mod list, pins the preset's builds, deletes jars from the previous preset and resets the loader install. Stop the instance first.",
            "inputSchema": object_schema(json!({
                "profileId": { "type": "string" },
                "profile": { "type": "string" },
                "presetId": { "type": "string" },
                "preset": { "type": "string" }
            }), &[])
        },
        {
            "name": "preset_diff",
            "description": "Show which mods only one of two presets has (what one pack adds or removes).",
            "inputSchema": object_schema(json!({
                "a": { "type": "string", "description": "Preset id or name" },
                "b": { "type": "string", "description": "Preset id or name" }
            }), &["a", "b"]),
            "annotations": { "readOnlyHint": true }
        },

    ]))
}

fn account_tools() -> Vec<Value> {
    parse_tools(json!([
        {
            "name": "list_accounts",
            "description": "List Minecraft accounts in the launcher (Microsoft and offline) with their uuid, skin URL and which one launches.",
            "inputSchema": object_schema(json!({}), &[]),
            "annotations": { "readOnlyHint": true }
        },
        {
            "name": "set_active_account",
            "description": "Choose the account that launches. Pass an empty accountId to leave no account active.",
            "inputSchema": object_schema(json!({
                "accountId": { "type": "string" },
                "account": { "type": "string", "description": "Account name, used when accountId is omitted" }
            }), &[])
        },
        {
            "name": "add_offline_account",
            "description": "Add an offline account (no Microsoft sign-in; works on offline-mode servers).",
            "inputSchema": object_schema(json!({
                "name": { "type": "string", "description": "Player name, up to 16 characters" }
            }), &["name"])
        },
        {
            "name": "remove_account",
            "description": "Remove a Minecraft account from the launcher.",
            "inputSchema": object_schema(json!({
                "accountId": { "type": "string" },
                "account": { "type": "string" }
            }), &[]),
            "annotations": { "destructiveHint": true }
        },
        {
            "name": "upload_skin",
            "description": "Upload a 64x64 PNG from this computer to a Microsoft account and make it the active skin. Offline accounts cannot have skins.",
            "inputSchema": object_schema(json!({
                "accountId": { "type": "string" },
                "account": { "type": "string", "description": "Account name; defaults to the active account" },
                "path": { "type": "string", "description": "Absolute path to the PNG" },
                "slim": { "type": "boolean", "description": "Slim (Alex) skin model; false for classic (Steve)" }
            }), &["path"])
        },
        {
            "name": "refresh_skin",
            "description": "Re-read the account's Mojang profile so a skin changed on minecraft.net appears here. Only a changed texture invalidates the cached PNG.",
            "inputSchema": object_schema(json!({
                "accountId": { "type": "string" },
                "account": { "type": "string", "description": "Defaults to the active account" }
            }), &[])
        },

    ]))
}

fn server_tools() -> Vec<Value> {
    parse_tools(json!([
        {
            "name": "list_servers",
            "description": "List the launcher's saved multiplayer servers.",
            "inputSchema": object_schema(json!({}), &[]),
            "annotations": { "readOnlyHint": true }
        },
        {
            "name": "add_server",
            "description": "Add a multiplayer server to the launcher's server list.",
            "inputSchema": object_schema(json!({
                "name": { "type": "string", "description": "Display name; defaults to the address" },
                "address": { "type": "string", "description": "host or host:port" },
                "profileId": { "type": "string", "description": "Profile this server belongs to; defaults to the active profile" },
                "note": { "type": "string" }
            }), &["address"])
        },
        {
            "name": "update_server",
            "description": "Edit a saved server's name, address, note or linked profile. Identify it with serverId or server (name); empty profileId unlinks it.",
            "inputSchema": object_schema(json!({
                "serverId": { "type": "string" },
                "server": { "type": "string", "description": "Current server name or address" },
                "name": { "type": "string" },
                "address": { "type": "string" },
                "note": { "type": "string" },
                "profileId": { "type": "string" }
            }), &[])
        },
        {
            "name": "remove_server",
            "description": "Remove a saved server by id, name or address.",
            "inputSchema": object_schema(json!({
                "serverId": { "type": "string" },
                "server": { "type": "string" },
                "address": { "type": "string" }
            }), &[]),
            "annotations": { "destructiveHint": true }
        },
        {
            "name": "ping_servers",
            "description": "Query every saved server (MOTD, player count, latency). Runs sequentially, so it is safe on a weak connection.",
            "inputSchema": object_schema(json!({}), &[]),
            "annotations": { "readOnlyHint": true }
        },

    ]))
}

fn system_tools() -> Vec<Value> {
    parse_tools(json!([
        {
            "name": "get_settings",
            "description": "Launcher settings: default memory, Java path, download concurrency, accent colour, developer mode, MCP status and the machine's memory ceiling.",
            "inputSchema": object_schema(json!({}), &[]),
            "annotations": { "readOnlyHint": true }
        },
        {
            "name": "update_settings",
            "description": "Change safe launcher settings. Memory is clamped to the machine's ceiling, concurrency to 1-12, and the accent must be a #RRGGBB hex colour.",
            "inputSchema": object_schema(json!({
                "memoryMb": { "type": "number", "description": "Default JVM heap for new profiles" },
                "javaPath": { "type": "string", "description": "Java executable; empty clears the override" },
                "downloadConcurrency": { "type": "number", "description": "Parallel downloads, 1-12" },
                "closeOnLaunch": { "type": "boolean" },
                "developerMode": { "type": "boolean" },
                "accentColor": { "type": "string", "description": "#RRGGBB" }
            }), &[])
        },
        {
            "name": "get_status",
            "description": "Launcher status: active profile and account, running profiles, counts, data directory and MCP port.",
            "inputSchema": object_schema(json!({}), &[]),
            "annotations": { "readOnlyHint": true }
        }
    ]))
}

fn tool_definitions() -> Value {
    let mut tools = Vec::new();
    tools.extend(profile_tools());
    tools.extend(preset_tools());
    tools.extend(account_tools());
    tools.extend(server_tools());
    tools.extend(system_tools());
    Value::Array(tools)
}

pub fn tool_count() -> usize {
    tools_overview().0
}

/// The tool count and one line per tool, built from a single table.
pub fn tools_overview() -> (usize, String) {
    let tools = tool_definitions();
    let list = tools.as_array().map(Vec::as_slice).unwrap_or(&[]);
    let mut lines = Vec::new();
    for tool in list {
        let name = tool["name"].as_str().unwrap_or_default();
        let description = tool["description"].as_str().unwrap_or_default();
        let first = description.split(". ").next().unwrap_or(description);
        lines.push(format!("- {name}: {}", first.trim_end_matches('.')));
    }
    (list.len(), lines.join("\n"))
}

// ---------------------------------------------------------------------------
// argument helpers
// ---------------------------------------------------------------------------

fn text(value: Option<&Value>) -> Option<String> {
    value
        .and_then(|value| value.as_str())
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

fn argument(args: &Value, key: &str) -> Result<String, String> {
    text(args.get(key)).ok_or_else(|| format!("{key} is required"))
}

fn flag(args: &Value, key: &str) -> Option<bool> {
    args.get(key).and_then(|value| value.as_bool())
}

fn number(args: &Value, key: &str) -> Option<u32> {
    args.get(key)
        .and_then(|value| value.as_u64())
        .map(|value| value.min(u32::MAX as u64) as u32)
}

fn profile_folders(store: &Store) -> HashSet<String> {
    store
        .profiles
        .iter()
        .map(|profile| profile.folder.to_lowercase())
        .filter(|folder| !folder.is_empty())
        .collect()
}

fn validate_loader(raw: &str) -> Result<String, String> {
    match raw.to_ascii_lowercase().as_str() {
        "vanilla" | "fabric" | "neoforge" | "weave" => Ok(raw.to_ascii_lowercase()),
        other => Err(format!(
            "loader must be vanilla, fabric, neoforge or weave (got '{other}')"
        )),
    }
}

/// Never let an assistant configure an instance that eats the whole machine.
fn memory_mb(value: u32) -> u32 {
    let ceiling = crate::memory_ceiling_mb().max(512);
    value.clamp(512, ceiling)
}

fn profile_id(store: &Store, args: &Value, allow_active: bool) -> Result<String, String> {
    if let Some(id) = text(args.get("profileId")) {
        if store.profile(&id).is_some() {
            return Ok(id);
        }
        return Err(format!("no profile with id '{id}' (use list_profiles)"));
    }
    if let Some(name) = text(args.get("profile")) {
        return store
            .profiles
            .iter()
            .find(|profile| profile.name.eq_ignore_ascii_case(&name))
            .map(|profile| profile.id.clone())
            .ok_or_else(|| format!("no profile named '{name}' (use list_profiles)"));
    }
    if allow_active {
        if let Some(id) = store.active_profile.clone() {
            if store.profile(&id).is_some() {
                return Ok(id);
            }
        }
    }
    Err("pass profileId (or profile name); list_profiles shows both".into())
}

fn preset_by_key(store: &Store, key: &str) -> Option<Preset> {
    store.preset(key).cloned().or_else(|| {
        store
            .presets
            .iter()
            .find(|preset| preset.name.eq_ignore_ascii_case(key))
            .cloned()
    })
}

fn find_preset(store: &Store, args: &Value) -> Result<Preset, String> {
    if let Some(id) = text(args.get("presetId")) {
        return preset_by_key(store, &id)
            .ok_or_else(|| format!("no preset with id '{id}' (use list_presets)"));
    }
    if let Some(name) = text(args.get("preset")) {
        return store
            .presets
            .iter()
            .find(|preset| preset.name.eq_ignore_ascii_case(&name))
            .cloned()
            .ok_or_else(|| format!("no preset named '{name}' (use list_presets)"));
    }
    Err("pass presetId (or preset name); list_presets shows both".into())
}

fn find_mod<'a>(profile: &'a Profile, args: &Value) -> Result<&'a ProfileMod, String> {
    if let Some(id) = text(args.get("modId")) {
        return profile
            .mods
            .iter()
            .find(|entry| entry.id == id)
            .ok_or_else(|| format!("no mod with id '{id}' (get_profile lists its mods)"));
    }
    let key = text(args.get("project"))
        .ok_or("pass modId or project (slug or mod name)")?;
    profile
        .mods
        .iter()
        .find(|entry| {
            entry
                .slug
                .as_deref()
                .map(|slug| slug.eq_ignore_ascii_case(&key))
                .unwrap_or(false)
                || entry.name.eq_ignore_ascii_case(&key)
        })
        .ok_or_else(|| format!("'{key}' is not on this profile (get_profile lists its mods)"))
}

fn find_server(store: &Store, args: &Value) -> Result<Server, String> {
    if let Some(id) = text(args.get("serverId")) {
        return store
            .servers
            .iter()
            .find(|server| server.id == id)
            .cloned()
            .ok_or_else(|| format!("no server with id '{id}' (use list_servers)"));
    }
    if let Some(name) = text(args.get("server")) {
        return store
            .servers
            .iter()
            .find(|server| {
                server.name.eq_ignore_ascii_case(&name)
                    || server.address.eq_ignore_ascii_case(&name)
            })
            .cloned()
            .ok_or_else(|| format!("no server named '{name}' (use list_servers)"));
    }
    if let Some(address) = text(args.get("address")) {
        return store
            .servers
            .iter()
            .find(|server| server.address.eq_ignore_ascii_case(&address))
            .cloned()
            .ok_or_else(|| format!("no server at '{address}' (use list_servers)"));
    }
    Err("pass serverId, server name or address".into())
}

fn account_id(store: &Store, args: &Value, allow_active: bool) -> Result<String, String> {
    if let Some(id) = text(args.get("accountId")) {
        if store.account(&id).is_some() {
            return Ok(id);
        }
        return Err(format!("no account with id '{id}' (use list_accounts)"));
    }
    if let Some(name) = text(args.get("account")) {
        return store
            .accounts
            .iter()
            .find(|account| account.name.eq_ignore_ascii_case(&name))
            .map(|account| account.id.clone())
            .ok_or_else(|| format!("no account named '{name}' (use list_accounts)"));
    }
    if allow_active {
        if let Some(id) = store.active_account.clone() {
            if store.account(&id).is_some() {
                return Ok(id);
            }
        }
    }
    Err("pass accountId (or account name); list_accounts shows both".into())
}

// ---------------------------------------------------------------------------
// serialisation
// ---------------------------------------------------------------------------

fn mod_json(entry: &ProfileMod) -> Value {
    json!({
        "id": entry.id,
        "name": entry.name,
        "source": entry.source,
        "slug": entry.slug,
        "versionId": entry.version_id,
        "version": entry.version,
        "fileName": entry.file_name,
        "url": entry.url,
        "enabled": entry.enabled,
        "fromPreset": entry.from_preset,
    })
}

fn profile_json(profile: &Profile, full: bool) -> Value {
    let enabled = profile.mods.iter().filter(|entry| entry.enabled).count();
    let mut value = json!({
        "id": profile.id,
        "profileId": profile.id,
        "name": profile.name,
        "folder": profile.folder,
        "loader": profile.loader,
        "loaderVersion": profile.loader_version,
        "minecraft": profile.minecraft,
        "memoryMb": profile.memory_mb,
        "presetId": profile.preset_id,
        "icon": profile.icon,
        "pinned": profile.pinned,
        "running": profile.running,
        "installed": profile.installed,
        "created": profile.created,
        "lastPlayed": profile.last_played,
        "playtimeSeconds": profile.playtime_seconds,
        "modCount": enabled,
        "totalMods": profile.mods.len(),
    });
    if full {
        if let Some(map) = value.as_object_mut() {
            map.insert("jvmArgs".into(), json!(profile.jvm_args));
            map.insert("gameDir".into(), json!(profile.game_dir));
            map.insert("javaPath".into(), json!(profile.java_path));
            map.insert(
                "mods".into(),
                json!(profile.mods.iter().map(mod_json).collect::<Vec<_>>()),
            );
        }
    }
    value
}

fn preset_mod_json(entry: &PresetMod) -> Value {
    json!({
        "name": entry.name,
        "title": entry.title,
        "source": entry.source,
        "slug": entry.slug,
        "versionId": entry.version_id,
        "url": entry.url,
        "description": entry.description,
    })
}

fn preset_json(preset: &Preset, full: bool) -> Value {
    let mut value = json!({
        "id": preset.id,
        "presetId": preset.id,
        "name": preset.name,
        "family": preset.family,
        "loader": preset.loader,
        "minecraft": preset.minecraft,
        "description": preset.description,
        "source": preset.source,
        "isLatestTarget": preset.is_latest_target,
        "updated": preset.updated,
        "modCount": preset.mods.len(),
    });
    if full {
        if let Some(map) = value.as_object_mut() {
            map.insert(
                "mods".into(),
                json!(preset.mods.iter().map(preset_mod_json).collect::<Vec<_>>()),
            );
        }
    }
    value
}

fn account_json(account: &Account, active: Option<&str>) -> Value {
    let expired = account.kind == "msa"
        && account
            .expires_at
            .map(|expires| expires < now())
            .unwrap_or(false);
    json!({
        "id": account.id,
        "accountId": account.id,
        "name": account.name,
        "uuid": account.uuid,
        "kind": account.kind,
        "skinUrl": account.skin_url,
        "expired": expired,
        "active": active == Some(account.id.as_str()),
    })
}

fn server_json(server: &Server, store: &Store) -> Value {
    json!({
        "id": server.id,
        "serverId": server.id,
        "name": server.name,
        "address": server.address,
        "profileId": server.profile_id,
        "profileName": server
            .profile_id
            .as_deref()
            .and_then(|id| store.profile(id))
            .map(|profile| profile.name.clone()),
        "note": server.note,
    })
}

fn settings_json(settings: &Settings) -> Value {
    json!({
        "memoryMb": settings.memory_mb,
        "memoryCeilingMb": crate::memory_ceiling_mb(),
        "javaPath": settings.java_path,
        "downloadConcurrency": settings.download_concurrency,
        "closeOnLaunch": settings.close_on_launch,
        "developerMode": settings.developer_mode,
        "accentColor": settings.accent_color,
        "mcpEnabled": settings.mcp_enabled,
        "mcpPort": settings.mcp_port,
        "curseforgeKeySet": settings
            .curseforge_api_key
            .as_deref()
            .map(|key| !key.trim().is_empty())
            .unwrap_or(false),
    })
}

// ---------------------------------------------------------------------------
// store mutations (pure: no network, no app handle, testable)
// ---------------------------------------------------------------------------

fn create_profile_in(store: &mut Store, args: &Value) -> Result<Profile, String> {
    let preset = match text(args.get("presetId")) {
        Some(id) => Some(
            preset_by_key(store, &id)
                .ok_or_else(|| format!("no preset with id '{id}' (use list_presets)"))?,
        ),
        None => None,
    };
    if let Some(preset) = preset.as_ref() {
        if let Some(raw) = text(args.get("loader")) {
            validate_loader(&raw)?;
        }
        crate::check_preset_target(
            preset,
            text(args.get("loader")).as_deref(),
            text(args.get("minecraft")).as_deref(),
        )?;
    }
    let loader = match text(args.get("loader")) {
        Some(raw) => validate_loader(&raw)?,
        None => preset
            .as_ref()
            .map(|preset| preset.loader.clone())
            .unwrap_or_else(|| "fabric".into()),
    };
    let minecraft = text(args.get("minecraft"))
        .or_else(|| preset.as_ref().map(|preset| preset.minecraft.clone()))
        .unwrap_or_else(|| "1.21.1".into());
    let name = text(args.get("name")).unwrap_or_else(|| "New profile".into());
    let id = new_id();
    let used = profile_folders(store);
    let profile = Profile {
        id: id.clone(),
        folder: unique_profile_folder(&name, &id, &used),
        name,
        loader,
        loader_version: None,
        minecraft,
        memory_mb: number(args, "memoryMb")
            .map(memory_mb)
            .unwrap_or_else(|| memory_mb(store.settings.memory_mb)),
        jvm_args: String::new(),
        game_dir: None,
        java_path: None,
        preset_id: preset.as_ref().map(|preset| preset.id.clone()),
        icon: text(args.get("icon")),
        pinned: flag(args, "pinned").unwrap_or(false),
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
    Ok(profile)
}

fn update_profile_in(store: &mut Store, dir: &Path, args: &Value) -> Result<Profile, String> {
    let id = profile_id(store, args, false)?;
    let index = store
        .profiles
        .iter()
        .position(|profile| profile.id == id)
        .ok_or("profile not found")?;
    let old = store.profiles[index].clone();
    let mut next = old.clone();
    if let Some(name) = text(args.get("name")) {
        next.name = name;
    }
    let mut reinstall = false;
    if let Some(raw) = text(args.get("loader")) {
        let loader = validate_loader(&raw)?;
        if loader != old.loader {
            next.loader = loader;
            reinstall = true;
        }
    }
    if let Some(minecraft) = text(args.get("minecraft")) {
        if minecraft != old.minecraft {
            next.minecraft = minecraft;
            reinstall = true;
        }
    }
    if reinstall {
        // A different loader or game version needs a fresh install; a pinned
        // loader build from the old target would not even start. A profile
        // backed by a preset cannot keep that preset's mods on another target.
        if let Some(preset) = old
            .preset_id
            .as_deref()
            .and_then(|id| store.preset(id))
        {
            if preset.loader != next.loader || preset.minecraft != next.minecraft {
                return Err(format!(
                    "this profile uses the '{}' preset ({} {}); apply a matching preset before changing loader or Minecraft",
                    preset.name, preset.loader, preset.minecraft
                ));
            }
        }
        next.loader_version = None;
        next.installed = false;
    }
    if let Some(memory) = number(args, "memoryMb") {
        next.memory_mb = memory_mb(memory);
    }
    if args.get("jvmArgs").is_some() {
        next.jvm_args = text(args.get("jvmArgs")).unwrap_or_default();
    }
    if args.get("javaPath").is_some() {
        next.java_path = text(args.get("javaPath"));
    }
    if args.get("gameDir").is_some() {
        next.game_dir = text(args.get("gameDir"));
    }
    if args.get("icon").is_some() {
        next.icon = text(args.get("icon"));
    }
    if let Some(pinned) = flag(args, "pinned") {
        next.pinned = pinned;
    }

    // Mirror save_profile: a rename carries the instance folder along, but only
    // when nothing is running inside it and the target name is free.
    if next.name != old.name && !old.running {
        let mut used = profile_folders(store);
        used.remove(&old.folder.to_lowercase());
        let folder = unique_profile_folder(&next.name, &next.id, &used);
        if folder != old.folder && !folder.is_empty() {
            let from = mc::instance_dir_named(
                dir,
                if old.folder.is_empty() {
                    &old.id
                } else {
                    &old.folder
                },
            );
            let to = mc::instance_dir_named(dir, &folder);
            if !to.exists() {
                if from.exists() {
                    std::fs::rename(&from, &to)
                        .map_err(|error| format!("cannot rename the instance folder: {error}"))?;
                }
                // No directory yet (never launched), so point at the new name;
                // otherwise the first launch would create the old one.
                next.folder = folder;
            }
        }
    }

    // History and ignore state are not edited by this tool.
    next.created = old.created;
    next.playtime_seconds = old.playtime_seconds;
    next.last_played = old.last_played;
    next.ignored_preflight_errors = old.ignored_preflight_errors;
    next.ignored_preflight_signature = old.ignored_preflight_signature.clone();
    store.profiles[index] = next.clone();
    Ok(next)
}

fn delete_profile_in(store: &mut Store, args: &Value) -> Result<Profile, String> {
    let id = profile_id(store, args, false)?;
    let profile = store.profile(&id).cloned().ok_or("profile not found")?;
    if profile.running {
        return Err("that profile is running — stop the game before deleting it".into());
    }
    store.profiles.retain(|item| item.id != id);
    if store.active_profile.as_deref() == Some(&id) {
        store.active_profile = store.profiles.first().map(|profile| profile.id.clone());
    }
    Ok(profile)
}

fn duplicate_profile_in(store: &mut Store, args: &Value) -> Result<Profile, String> {
    let id = profile_id(store, args, false)?;
    let source = store.profile(&id).cloned().ok_or("profile not found")?;
    let mut copy = source.clone();
    copy.id = new_id();
    copy.name = text(args.get("name")).unwrap_or_else(|| format!("{} copy", source.name));
    copy.folder = unique_profile_folder(&copy.name, &copy.id, &profile_folders(store));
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
    Ok(copy)
}

fn set_active_profile_in(store: &mut Store, args: &Value) -> Result<Value, String> {
    let id = profile_id(store, args, false)?;
    store.active_profile = Some(id.clone());
    let name = store
        .profile(&id)
        .map(|profile| profile.name.clone())
        .unwrap_or_default();
    Ok(json!({ "activeProfileId": id, "name": name }))
}

/// Builds a preset from tool arguments without touching the store, so its mods
/// can be resolved before anything is written.
fn preset_draft(args: &Value) -> Result<Preset, String> {
    let name = argument(args, "name")?;
    let loader = match text(args.get("loader")) {
        Some(raw) => validate_loader(&raw)?,
        None => "fabric".into(),
    };
    if loader == "vanilla" {
        return Err("a preset is a mod set: use fabric or neoforge".into());
    }
    Ok(Preset {
        id: text(args.get("id")).unwrap_or_default(),
        family: None,
        name,
        loader,
        minecraft: text(args.get("minecraft")).unwrap_or_else(|| "1.21.1".into()),
        description: text(args.get("description")),
        mods: Vec::new(),
        is_latest_target: flag(args, "isLatestTarget").unwrap_or(false),
        source: "user".into(),
        updated: now(),
    })
}

fn create_preset_in(store: &mut Store, args: &Value) -> Result<Preset, String> {
    let mut preset = preset_draft(args)?;
    if preset.id.is_empty() {
        preset.id = new_id();
    } else if store.preset(&preset.id).is_some() {
        return Err(format!("a preset with id '{}' already exists", preset.id));
    }
    preset.updated = now();
    store.presets.push(preset.clone());
    Ok(preset)
}

fn update_preset_in(store: &mut Store, args: &Value) -> Result<Preset, String> {
    let mut preset = find_preset(store, args)?;
    if preset.source == "seed" {
        return Err(
            "built-in presets can't be edited — use duplicate_preset to make your own copy".into(),
        );
    }
    if let Some(name) = text(args.get("name")) {
        preset.name = name;
    }
    let next_loader = match text(args.get("loader")) {
        Some(raw) => {
            let loader = validate_loader(&raw)?;
            if loader == "vanilla" {
                return Err("a preset is a mod set: use fabric or neoforge".into());
            }
            Some(loader)
        }
        None => None,
    };
    let next_minecraft = text(args.get("minecraft"));
    let retarget = next_loader
        .as_deref()
        .map(|loader| loader != preset.loader)
        .unwrap_or(false)
        || next_minecraft
            .as_deref()
            .map(|minecraft| minecraft != preset.minecraft)
            .unwrap_or(false);
    if retarget && !preset.mods.is_empty() {
        return Err(
            "this preset has pinned mods — remove them (or duplicate the preset) before changing the loader or Minecraft version"
                .into(),
        );
    }
    if let Some(loader) = next_loader {
        preset.loader = loader;
    }
    if let Some(minecraft) = next_minecraft {
        preset.minecraft = minecraft;
    }
    if args.get("description").is_some() {
        preset.description = text(args.get("description"));
    }
    if let Some(latest) = flag(args, "isLatestTarget") {
        preset.is_latest_target = latest;
    }
    preset.updated = now();
    let result = preset.clone();
    if let Some(existing) = store
        .presets
        .iter_mut()
        .find(|item| item.id == preset.id)
    {
        *existing = preset;
    }
    Ok(result)
}

fn delete_preset_in(store: &mut Store, args: &Value) -> Result<Preset, String> {
    let preset = find_preset(store, args)?;
    if preset.source == "seed" {
        return Err("built-in presets can't be deleted".into());
    }
    store.presets.retain(|item| item.id != preset.id);
    // Keep the mods, drop the dangling link so the UI does not look for a
    // preset that no longer exists.
    for profile in store.profiles.iter_mut() {
        if profile.preset_id.as_deref() == Some(preset.id.as_str()) {
            profile.preset_id = None;
        }
    }
    Ok(preset)
}

fn duplicate_preset_in(store: &mut Store, args: &Value) -> Result<Preset, String> {
    let source = find_preset(store, args)?;
    let mut copy = source.clone();
    copy.id = new_id();
    copy.name = text(args.get("name")).unwrap_or_else(|| format!("{} (copy)", source.name));
    copy.source = "user".into();
    copy.is_latest_target = false;
    copy.updated = now();
    store.presets.push(copy.clone());
    Ok(copy)
}

fn upsert_preset_mod(store: &mut Store, preset_id: &str, entry: PresetMod) -> Result<Preset, String> {
    {
        let preset = store
            .presets
            .iter()
            .find(|preset| preset.id == preset_id)
            .ok_or("preset not found")?;
        if preset.source == "seed" {
            return Err(
                "built-in presets can't be edited — use duplicate_preset to make your own copy"
                    .into(),
            );
        }
    }
    let preset = store
        .presets
        .iter_mut()
        .find(|preset| preset.id == preset_id)
        .ok_or("preset not found")?;
    let mut replace = None;
    for (index, existing) in preset.mods.iter().enumerate() {
        let slug_match = entry
            .slug
            .as_deref()
            .filter(|slug| !slug.is_empty())
            .map(|slug| {
                existing
                    .slug
                    .as_deref()
                    .map(|value| value.eq_ignore_ascii_case(slug))
                    .unwrap_or(false)
            })
            .unwrap_or(false);
        if existing.source == entry.source
            && (slug_match
                || existing.name.eq_ignore_ascii_case(&entry.name)
                || existing.title.eq_ignore_ascii_case(&entry.title))
        {
            replace = Some(index);
            break;
        }
    }
    match replace {
        Some(index) => preset.mods[index] = entry,
        None => preset.mods.push(entry),
    }
    preset.updated = now();
    Ok(preset.clone())
}

fn remove_preset_mod_in(store: &mut Store, args: &Value) -> Result<(Preset, usize), String> {
    let preset_id = find_preset(store, args)?.id;
    {
        let preset = store
            .presets
            .iter()
            .find(|preset| preset.id == preset_id)
            .ok_or("preset not found")?;
        if preset.source == "seed" {
            return Err(
                "built-in presets can't be edited — use duplicate_preset to make your own copy"
                    .into(),
            );
        }
    }
    let key = argument(args, "name")?;
    let preset = store
        .presets
        .iter_mut()
        .find(|preset| preset.id == preset_id)
        .ok_or("preset not found")?;
    let before = preset.mods.len();
    preset.mods.retain(|entry| {
        !(entry.name.eq_ignore_ascii_case(&key)
            || entry.title.eq_ignore_ascii_case(&key)
            || entry
                .slug
                .as_deref()
                .map(|slug| slug.eq_ignore_ascii_case(&key))
                .unwrap_or(false))
    });
    let removed = before - preset.mods.len();
    preset.updated = now();
    Ok((preset.clone(), removed))
}

fn apply_preset_in(store: &mut Store, dir: &Path, args: &Value) -> Result<Value, String> {
    let preset = find_preset(store, args)?;
    let id = profile_id(store, args, false)?;
    let profile = store.profile(&id).cloned().ok_or("profile not found")?;
    if profile.running {
        return Err("that profile is running — stop the game before applying a preset".into());
    }
    store.snapshot_profile(&id, &format!("Applied preset {}", preset.name));
    let next = modrinth::preset_to_mods(&preset);
    let mods_dir = mc::instance_dir(dir, &profile).join("mods");
    // Drop jars that only belonged to the previous selection: keeping them
    // would load both the old and the new build of a mod.
    for old in profile.mods.iter().filter(|entry| entry.from_preset) {
        if modrinth::keeps_preset_jar(old, &next) {
            continue;
        }
        if let Some(file) = old.file_name.as_deref().filter(|file| !file.is_empty()) {
            let _ = std::fs::remove_file(mods_dir.join(file));
            let _ = std::fs::remove_file(mods_dir.join(format!("{file}.disabled")));
        }
    }
    let mods = next.len();
    let profile = store.profile_mut(&id).ok_or("profile not found")?;
    profile.mods = next;
    profile.preset_id = Some(preset.id.clone());
    profile.loader = preset.loader.clone();
    profile.minecraft = preset.minecraft.clone();
    profile.loader_version = None;
    profile.installed = false;
    Ok(json!({
        "applied": preset.name,
        "presetId": preset.id,
        "profileId": id,
        "loader": preset.loader,
        "minecraft": preset.minecraft,
        "mods": mods,
    }))
}

fn add_server_in(store: &mut Store, args: &Value) -> Result<Server, String> {
    let address = argument(args, "address")?;
    let profile_id = match text(args.get("profileId")) {
        Some(id) => {
            if store.profile(&id).is_none() {
                return Err(format!("no profile with id '{id}' (use list_profiles)"));
            }
            Some(id)
        }
        None => store.active_profile.clone(),
    };
    let server = Server {
        id: new_id(),
        name: text(args.get("name")).unwrap_or_else(|| address.clone()),
        address,
        profile_id,
        note: text(args.get("note")),
    };
    store.servers.push(server.clone());
    Ok(server)
}

fn update_server_in(store: &mut Store, args: &Value) -> Result<Server, String> {
    let current = find_server(store, args)?;
    let mut next = current.clone();
    if let Some(name) = text(args.get("name")) {
        next.name = name;
    }
    if let Some(address) = text(args.get("address")) {
        next.address = address;
    }
    if args.get("note").is_some() {
        next.note = text(args.get("note"));
    }
    if args.get("profileId").is_some() {
        next.profile_id = match text(args.get("profileId")) {
            Some(id) => {
                if store.profile(&id).is_none() {
                    return Err(format!("no profile with id '{id}' (use list_profiles)"));
                }
                Some(id)
            }
            None => None,
        };
    }
    let result = next.clone();
    if let Some(existing) = store.servers.iter_mut().find(|item| item.id == current.id) {
        *existing = next;
    }
    Ok(result)
}

fn remove_server_in(store: &mut Store, args: &Value) -> Result<Server, String> {
    let server = find_server(store, args)?;
    store.servers.retain(|item| item.id != server.id);
    Ok(server)
}

fn set_active_account_in(store: &mut Store, args: &Value) -> Result<Value, String> {
    let clears = args
        .get("accountId")
        .map(|value| value.is_null() || value.as_str().map(|text| text.trim().is_empty()).unwrap_or(false))
        .unwrap_or(false)
        || args
            .get("account")
            .map(|value| value.is_null() || value.as_str().map(|text| text.trim().is_empty()).unwrap_or(false))
            .unwrap_or(false);
    if clears {
        store.active_account = None;
        return Ok(json!({ "activeAccountId": Value::Null, "name": Value::Null }));
    }
    let id = account_id(store, args, false)?;
    let name = store
        .account(&id)
        .map(|account| account.name.clone())
        .unwrap_or_default();
    store.active_account = Some(id.clone());
    Ok(json!({ "activeAccountId": id, "name": name }))
}

fn add_offline_account_in(store: &mut Store, args: &Value) -> Result<Account, String> {
    let name = argument(args, "name")?;
    crate::add_offline_account_in(store, &name)
}

fn remove_account_in(store: &mut Store, args: &Value) -> Result<Account, String> {
    let id = account_id(store, args, false)?;
    let account = store.account(&id).cloned().ok_or("account not found")?;
    store.accounts.retain(|item| item.id != id);
    if store.active_account.as_deref() == Some(&id) {
        store.active_account = store.accounts.first().map(|item| item.id.clone());
    }
    Ok(account)
}

fn update_settings_in(store: &mut Store, args: &Value) -> Result<Value, String> {
    if let Some(memory) = number(args, "memoryMb") {
        store.settings.memory_mb = memory_mb(memory);
    }
    if args.get("javaPath").is_some() {
        store.settings.java_path = text(args.get("javaPath"));
    }
    if let Some(concurrency) = number(args, "downloadConcurrency") {
        // The UI slider is 1-12; the same bound keeps a scripted client from
        // opening 40 downloads on this machine.
        store.settings.download_concurrency = concurrency.clamp(1, 12);
    }
    if let Some(close) = flag(args, "closeOnLaunch") {
        store.settings.close_on_launch = close;
    }
    if let Some(developer) = flag(args, "developerMode") {
        store.settings.developer_mode = developer;
    }
    if let Some(raw) = text(args.get("accentColor")) {
        store.settings.accent_color = normalize_accent(&raw)
            .ok_or("accentColor must be a hex colour like #1FC7FF")?;
    }
    Ok(settings_json(&store.settings))
}

fn normalize_accent(raw: &str) -> Option<String> {
    let trimmed = raw.trim().trim_start_matches('#');
    if trimmed.len() == 6 && trimmed.chars().all(|character| character.is_ascii_hexdigit()) {
        Some(format!("#{}", trimmed.to_ascii_uppercase()))
    } else {
        None
    }
}

// ---------------------------------------------------------------------------
// network-backed helpers
// ---------------------------------------------------------------------------

#[derive(Clone)]
struct ProjectInfo {
    project_id: String,
    slug: String,
    title: String,
    description: String,
    icon: Option<String>,
}

impl From<modrinth::ModHit> for ProjectInfo {
    fn from(hit: modrinth::ModHit) -> Self {
        ProjectInfo {
            project_id: hit.project_id,
            slug: hit.slug,
            title: hit.title,
            description: hit.description,
            icon: hit.icon_url,
        }
    }
}

async fn modrinth_project_info(
    http: &reqwest::Client,
    query: &str,
    loader: &str,
    minecraft: &str,
) -> Result<ProjectInfo, String> {
    match modrinth::project(http, query).await {
        Ok(hit) => Ok(hit.into()),
        Err(_) => {
            let page = modrinth::search(http, query, loader, minecraft, 0).await?;
            let hit = page
                .hits
                .into_iter()
                .next()
                .ok_or_else(|| format!("no Modrinth project matched '{query}'"))?;
            Ok(hit.into())
        }
    }
}

fn version_supports(version: &modrinth::ModVersion, loader: &str, minecraft: &str) -> bool {
    let weave = loader == "weave";
    let loader_ok = loader == "vanilla"
        || version.loaders.iter().any(|value| {
            if weave {
                value.eq_ignore_ascii_case("fabric") || value.eq_ignore_ascii_case("neoforge")
            } else {
                value.eq_ignore_ascii_case(loader)
            }
        });
    let mc_ok = version
        .game_versions
        .iter()
        .any(|value| value == minecraft);
    loader_ok && mc_ok
}

fn unsupported(version: &modrinth::ModVersion, title: &str, loader: &str, minecraft: &str) -> String {
    format!(
        "{title} {} is not built for {loader} {minecraft}",
        version.version_number
    )
}

/// Resolves one preset-mod spec (Modrinth by default, CurseForge on request)
/// into a pinned `PresetMod`.
async fn resolve_preset_entry(
    http: &reqwest::Client,
    curseforge_key: &str,
    preset: &Preset,
    spec: &Value,
) -> Result<PresetMod, String> {
    let source = text(spec.get("source")).unwrap_or_else(|| "modrinth".into());
    let project = spec
        .as_str()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .or_else(|| text(spec.get("project")))
        .or_else(|| text(spec.get("slug")));
    let version_id = text(spec.get("versionId"));
    match source.to_ascii_lowercase().as_str() {
        "modrinth" => {
            let (info, version) = if let Some(id) = version_id {
                let version = modrinth::version_by_id(http, &id).await?;
                let info = match project.as_deref() {
                    Some(name) => {
                        let info =
                            modrinth_project_info(http, name, &preset.loader, &preset.minecraft)
                                .await?;
                        if !info.project_id.eq_ignore_ascii_case(&version.project_id) {
                            return Err(format!(
                                "version {id} belongs to {}, not {name}",
                                info.title
                            ));
                        }
                        info
                    }
                    None => {
                        modrinth_project_info(
                            http,
                            &version.project_id,
                            &preset.loader,
                            &preset.minecraft,
                        )
                        .await?
                    }
                };
                (info, version)
            } else {
                let name = project
                    .clone()
                    .ok_or("project is required for a Modrinth preset mod")?;
                let info =
                    modrinth_project_info(http, &name, &preset.loader, &preset.minecraft).await?;
                let version = modrinth::best_version(http, &info.slug, &preset.loader, &preset.minecraft)
                    .await?
                    .ok_or_else(|| {
                        format!(
                            "{} has no build for {} {}",
                            info.title, preset.loader, preset.minecraft
                        )
                    })?;
                (info, version)
            };
            if !version_supports(&version, &preset.loader, &preset.minecraft) {
                return Err(unsupported(
                    &version,
                    &info.title,
                    &preset.loader,
                    &preset.minecraft,
                ));
            }
            Ok(PresetMod {
                name: info.slug.clone(),
                title: info.title.clone(),
                source: "modrinth".into(),
                slug: Some(info.slug),
                version_id: Some(version.id),
                url: None,
                description: Some(info.description).filter(|text| !text.is_empty()),
            })
        }
        "curseforge" => {
            let project =
                project.ok_or("project (CurseForge slug or numeric id) is required")?;
            let project_id = if project.chars().all(|character| character.is_ascii_digit()) {
                project.clone()
            } else {
                curseforge::project_by_slug(http, curseforge_key, &project)
                    .await?
                    .map(|hit| hit.project_id)
                    .ok_or_else(|| format!("no CurseForge project matched '{project}'"))?
            };
            let hit = curseforge::project(http, curseforge_key, &project_id)
                .await
                .ok();
            let slug = hit
                .as_ref()
                .map(|hit| hit.slug.clone())
                .filter(|slug| !slug.is_empty())
                .unwrap_or_else(|| project.clone());
            let mut versions =
                curseforge::files(http, curseforge_key, &project_id, &preset.loader, &preset.minecraft)
                    .await?;
            let file = match version_id {
                Some(id) => {
                    let found = versions.iter().find(|file| file.id == id).cloned();
                    match found {
                        Some(file) => file,
                        None => {
                            // A pinned file can be older than the loader filter
                            // window; ask once more without the loader facet.
                            let all = curseforge::files(
                                http,
                                curseforge_key,
                                &project_id,
                                "",
                                &preset.minecraft,
                            )
                            .await?;
                            all.into_iter()
                                .find(|file| file.id == id)
                                .ok_or_else(|| {
                                    format!("CurseForge file {id} does not exist for {project_id}")
                                })?
                        }
                    }
                }
                None => {
                    if versions.is_empty() {
                        return Err(format!(
                            "CurseForge project {project_id} has no build for {} {}",
                            preset.loader, preset.minecraft
                        ));
                    }
                    versions.remove(0)
                }
            };
            if file.file.is_none() {
                return Err(format!(
                    "CurseForge does not allow third-party downloads for '{}'",
                    hit.as_ref().map(|hit| hit.title.as_str()).unwrap_or(&project)
                ));
            }
            let title = hit
                .as_ref()
                .map(|hit| hit.title.clone())
                .filter(|title| !title.is_empty())
                .unwrap_or_else(|| file.name.clone());
            let url = if slug.chars().all(|character| character.is_ascii_digit()) {
                None
            } else {
                Some(format!(
                    "https://www.curseforge.com/minecraft/mc-mods/{slug}"
                ))
            };
            Ok(PresetMod {
                name: title.clone(),
                title,
                source: "curseforge".into(),
                slug: Some(slug),
                version_id: Some(file.id),
                url,
                description: hit
                    .map(|hit| hit.description)
                    .filter(|text| !text.is_empty()),
            })
        }
        other => Err(format!(
            "source must be modrinth or curseforge (got '{other}')"
        )),
    }
}

// ---------------------------------------------------------------------------
// shared state helpers
// ---------------------------------------------------------------------------

fn save(shared: &McpShared, store: &Store) -> Result<(), String> {
    store
        .save(&shared.dir)
        .map_err(|error| format!("cannot save launcher state: {error}"))
}

fn notify(shared: &McpShared) {
    let _ = shared.app.emit("state-changed", ());
}

fn read_store<T>(
    shared: &McpShared,
    action: impl FnOnce(&Store) -> Result<T, String>,
) -> Result<T, String> {
    let store = shared.store.lock().map_err(|_| "state lock poisoned")?;
    action(&store)
}

fn write_store<T>(
    shared: &McpShared,
    action: impl FnOnce(&mut Store, &Path) -> Result<T, String>,
) -> Result<T, String> {
    let mut store = shared.store.lock().map_err(|_| "state lock poisoned")?;
    let value = action(&mut store, &shared.dir)?;
    save(shared, &store)?;
    drop(store);
    notify(shared);
    Ok(value)
}

fn curseforge_key(shared: &McpShared) -> String {
    shared
        .store
        .lock()
        .map(|store| curseforge::key(store.settings.curseforge_api_key.as_deref()))
        .unwrap_or_else(|_| curseforge::key(None))
}

// ---------------------------------------------------------------------------
// tools
// ---------------------------------------------------------------------------

/// A pinned CurseForge file must still match the profile. The files endpoint
/// filters by loader, but an id older than its 50-file window is fetched
/// directly, which used to let a Forge-only file onto a Fabric profile.
fn check_curseforge_build(
    build: &modrinth::ModVersion,
    loader: &str,
    minecraft: &str,
) -> Result<(), String> {
    if !build.game_versions.is_empty()
        && !build.game_versions.iter().any(|version| version == minecraft)
    {
        return Err(format!(
            "CurseForge file {} is not for Minecraft {minecraft}",
            build.id
        ));
    }
    if !build.loaders.is_empty()
        && !build
            .loaders
            .iter()
            .any(|name| name.eq_ignore_ascii_case(loader))
    {
        return Err(format!(
            "CurseForge file {} is not a {loader} build",
            build.id
        ));
    }
    Ok(())
}

fn add_curseforge_mod(
    shared: &McpShared,
    args: &Value,
    profile_id: &str,
    loader: &str,
    minecraft: &str,
) -> Result<Value, String> {
    let project = argument(args, "project")?;
    let version_id = text(args.get("versionId"));
    let key = curseforge_key(shared);
    let resolved: Result<(Option<modrinth::ModHit>, modrinth::ModVersion), String> =
        shared.rt.block_on(async {
            let project_id = if project.chars().all(|character| character.is_ascii_digit()) {
                project.clone()
            } else {
                curseforge::project_by_slug(&shared.http, &key, &project)
                    .await?
                    .map(|hit| hit.project_id)
                    .ok_or_else(|| format!("no CurseForge project matched '{project}'"))?
            };
            let info = curseforge::project(&shared.http, &key, &project_id)
                .await
                .ok();
            let files =
                curseforge::files(&shared.http, &key, &project_id, loader, minecraft).await?;
            let build = match version_id {
                Some(id) => {
                    let found = files.iter().find(|file| file.id == id).cloned();
                    match found {
                        Some(file) => file,
                        None => curseforge::file(&shared.http, &key, &project_id, &id)
                            .await?
                            .ok_or_else(|| {
                                format!("CurseForge file {id} does not exist for {project_id}")
                            })?,
                    }
                }
                None => files.into_iter().next().ok_or_else(|| {
                    format!(
                        "CurseForge project {project_id} has no build for {loader} {minecraft}"
                    )
                })?,
            };
            check_curseforge_build(&build, loader, minecraft)?;
            if build.file.is_none() {
                return Err(format!(
                    "CurseForge does not allow third-party downloads for '{}'",
                    info.as_ref()
                        .map(|hit| hit.title.as_str())
                        .unwrap_or(&project)
                ));
            }
            Ok((info, build))
        });
    let (info, build) = resolved?;
    let title = info
        .as_ref()
        .map(|hit| hit.title.clone())
        .filter(|title| !title.is_empty())
        .unwrap_or_else(|| build.name.clone());
    let slug = info
        .as_ref()
        .map(|hit| hit.project_id.clone())
        .filter(|id| !id.is_empty())
        .unwrap_or_else(|| build.project_id.clone());
    let icon = info.as_ref().and_then(|hit| hit.icon_url.clone());

    let mut store = shared.store.lock().map_err(|_| "state lock poisoned")?;
    let already = store
        .profile(profile_id)
        .map(|profile| {
            profile.mods.iter().any(|entry| {
                entry
                    .slug
                    .as_deref()
                    .map(|value| value.eq_ignore_ascii_case(&slug))
                    .unwrap_or(false)
                    || entry.name.eq_ignore_ascii_case(&title)
            })
        })
        .unwrap_or(false);
    if already {
        return Ok(json!({
            "added": false,
            "alreadyInstalled": true,
            "name": title,
            "profileId": profile_id,
            "source": "curseforge",
        }));
    }
    store.snapshot_profile(profile_id, &format!("Added {title}"));
    let Some(profile) = store.profile_mut(profile_id) else {
        return Err("profile disappeared".into());
    };
    profile.mods.push(ProfileMod {
        id: new_id(),
        name: title.clone(),
        source: "curseforge".into(),
        slug: Some(slug),
        version_id: Some(build.id.clone()),
        version: Some(build.version_number.clone()),
        file_name: None,
        enabled: true,
        icon,
        url: None,
        from_preset: false,
    });
    save(shared, &store)?;
    drop(store);
    notify(shared);
    Ok(json!({
        "added": true,
        "name": title,
        "version": build.version_number,
        "versionId": build.id,
        "profileId": profile_id,
        "source": "curseforge",
    }))
}

fn add_mod_tool(shared: &McpShared, args: &Value) -> Result<Value, String> {
    let project = argument(args, "project")?;
    let version_id = text(args.get("versionId"));
    let (profile_id, loader, minecraft) = {
        let store = shared.store.lock().map_err(|_| "state lock poisoned")?;
        let id = profile_id(&store, args, true)?;
        let profile = store.profile(&id).ok_or("profile not found")?;
        crate::require_mod_capable(profile)?;
        (id, profile.loader.clone(), profile.minecraft.clone())
    };
    let source = text(args.get("source")).unwrap_or_else(|| "modrinth".into());
    if source.eq_ignore_ascii_case("curseforge") {
        return add_curseforge_mod(shared, args, &profile_id, &loader, &minecraft);
    }
    if !source.eq_ignore_ascii_case("modrinth") {
        return Err(format!(
            "source must be modrinth or curseforge (got '{source}')"
        ));
    }
    let resolved: Result<(ProjectInfo, modrinth::ModVersion), String> =
        shared.rt.block_on(async {
            if let Some(id) = version_id {
                let version = modrinth::version_by_id(&shared.http, &id).await?;
                if !version_supports(&version, &loader, &minecraft) {
                    return Err(format!(
                        "version {id} is not built for {loader} {minecraft}"
                    ));
                }
                let info =
                    modrinth_project_info(&shared.http, &project, &loader, &minecraft).await?;
                if !info.project_id.eq_ignore_ascii_case(&version.project_id) {
                    return Err(format!(
                        "version {id} belongs to {}, not {project}",
                        info.title
                    ));
                }
                Ok((info, version))
            } else {
                let info =
                    modrinth_project_info(&shared.http, &project, &loader, &minecraft).await?;
                let version =
                    modrinth::best_version(&shared.http, &info.slug, &loader, &minecraft)
                        .await?
                        .ok_or_else(|| {
                            format!(
                                "{} has no build for {loader} {minecraft}",
                                info.title
                            )
                        })?;
                Ok((info, version))
            }
        });
    let (info, version) = resolved?;

    let mut store = shared.store.lock().map_err(|_| "state lock poisoned")?;
    let already = store
        .profile(&profile_id)
        .map(|profile| {
            profile.mods.iter().any(|entry| {
                entry
                    .slug
                    .as_deref()
                    .map(|slug| slug.eq_ignore_ascii_case(&info.slug))
                    .unwrap_or(false)
                    || entry.name.eq_ignore_ascii_case(&info.title)
            })
        })
        .unwrap_or(false);
    if already {
        return Ok(json!({
            "added": false,
            "alreadyInstalled": true,
            "name": info.title,
            "profileId": profile_id,
        }));
    }
    store.snapshot_profile(&profile_id, &format!("Added {}", info.title));
    let Some(profile) = store.profile_mut(&profile_id) else {
        return Err("profile disappeared".into());
    };
    profile.mods.push(ProfileMod {
        id: new_id(),
        name: info.title.clone(),
        source: "modrinth".into(),
        slug: Some(info.slug.clone()),
        version_id: Some(version.id.clone()),
        version: Some(version.version_number.clone()),
        file_name: None,
        enabled: true,
        icon: info.icon.clone(),
        url: None,
        from_preset: false,
    });
    save(shared, &store)?;
    drop(store);
    notify(shared);
    Ok(json!({
        "added": true,
        "name": info.title,
        "version": version.version_number,
        "versionId": version.id,
        "profileId": profile_id,
    }))
}

fn remove_mod_tool(shared: &McpShared, args: &Value) -> Result<Value, String> {
    let (profile_id, entry, duplicate_file, mods_dir) = {
        let mut store = shared.store.lock().map_err(|_| "state lock poisoned")?;
        let id = profile_id(&store, args, true)?;
        let profile = store.profile(&id).cloned().ok_or("profile not found")?;
        if profile.running {
            return Err("that profile is running — stop the game before removing mods".into());
        }
        let entry = find_mod(&profile, args)?.clone();
        store.snapshot_profile(&id, &format!("Removed {}", entry.name));
        let duplicate_file = {
            let target = store.profile_mut(&id).ok_or("profile disappeared")?;
            target.mods.retain(|item| item.id != entry.id);
            target
                .mods
                .iter()
                .any(|item| item.file_name.is_some() && item.file_name == entry.file_name)
        };
        save(shared, &store)?;
        let mods_dir = mc::instance_dir(&shared.dir, &profile).join("mods");
        (id, entry, duplicate_file, mods_dir)
    };
    if !duplicate_file {
        if let Some(file) = entry.file_name.as_deref().filter(|file| !file.is_empty()) {
            let key = entry
                .version_id
                .clone()
                .unwrap_or_else(|| entry.id.clone());
            crate::park_or_remove_jar(&mods_dir, file, &entry.source, &key);
        }
    }
    notify(shared);
    Ok(json!({
        "removed": entry.name,
        "modId": entry.id,
        "profileId": profile_id,
    }))
}

/// Records a swapped build. Sourced mods must not keep a direct download URL:
/// `install_mods` takes the URL path for any entry that has one, which would
/// skip the pinned version, its SHA1 check and its dependency pass.
fn apply_build(entry: &mut ProfileMod, build: &modrinth::ModVersion, file_name: String) {
    entry.version_id = Some(build.id.clone());
    entry.version = Some(build.version_number.clone());
    entry.file_name = Some(file_name);
    entry.url = None;
}

fn set_mod_version_tool(shared: &McpShared, args: &Value) -> Result<Value, String> {
    let version_id = argument(args, "versionId")?;
    let (profile_id, profile, entry) = {
        let store = shared.store.lock().map_err(|_| "state lock poisoned")?;
        let id = profile_id(&store, args, true)?;
        let profile = store.profile(&id).cloned().ok_or("profile not found")?;
        if profile.running {
            return Err(
                "that profile is running — stop the game before changing a mod build".into(),
            );
        }
        crate::require_mod_capable(&profile)?;
        let entry = find_mod(&profile, args)?.clone();
        (id, profile, entry)
    };
    let loader = profile.loader.clone();
    let minecraft = profile.minecraft.clone();
    let build = match entry.source.as_str() {
        "modrinth" => shared.rt.block_on(async {
            let build = modrinth::version_by_id(&shared.http, &version_id).await?;
            if !version_supports(&build, &loader, &minecraft) {
                return Err(format!(
                    "version {version_id} is not built for {loader} {minecraft}"
                ));
            }
            if let Some(slug) = entry.slug.as_deref().filter(|slug| !slug.is_empty()) {
                match modrinth::project(&shared.http, slug).await {
                    Ok(info) => {
                        if !info.project_id.eq_ignore_ascii_case(&build.project_id) {
                            return Err(format!(
                                "version {version_id} belongs to a different project than {}",
                                entry.name
                            ));
                        }
                    }
                    // A pack can store the project id itself as the slug.
                    Err(_) if slug.eq_ignore_ascii_case(&build.project_id) => {}
                    Err(error) => {
                        return Err(format!(
                            "could not verify that version {version_id} belongs to {}: {error}",
                            entry.name
                        ))
                    }
                }
            }
            Ok::<modrinth::ModVersion, String>(build)
        })?,
        "curseforge" => {
            let key = curseforge_key(shared);
            let project = entry
                .slug
                .clone()
                .filter(|slug| !slug.is_empty())
                .or_else(|| {
                    entry.url.as_deref().and_then(curseforge::slug_from_url)
                })
                .ok_or("this mod has no CurseForge project id")?;
            let project_id = if project.chars().all(|character| character.is_ascii_digit()) {
                project
            } else {
                shared
                    .rt
                    .block_on(curseforge::project_by_slug(
                        &shared.http,
                        &key,
                        &project,
                    ))?
                    .map(|hit| hit.project_id)
                    .ok_or_else(|| format!("no CurseForge project matched '{project}'"))?
            };
            let mut files = shared.rt.block_on(curseforge::files(
                &shared.http,
                &key,
                &project_id,
                &loader,
                &minecraft,
            ))?;
            let found = files
                .iter()
                .find(|file| file.id == version_id)
                .cloned();
            let build = match found {
                Some(file) => file,
                None => shared
                    .rt
                    .block_on(curseforge::file(
                        &shared.http,
                        &key,
                        &project_id,
                        &version_id,
                    ))?
                    .ok_or_else(|| format!("CurseForge file {version_id} does not exist"))?,
            };
            check_curseforge_build(&build, &loader, &minecraft)?;
            build
        }
        other => {
            return Err(format!(
                "cannot change the build of a {other} mod; remove and re-add it instead"
            ))
        }
    };
    if build.file.is_none() {
        return Err(format!(
            "{}: this build has no downloadable file",
            entry.name
        ));
    }
    let mods_dir = mc::instance_dir(&shared.dir, &profile).join("mods");
    let previous_key = entry
        .version_id
        .clone()
        .or_else(|| entry.slug.clone())
        .unwrap_or_else(|| entry.id.clone());
    let file_name = shared.rt.block_on(crate::install_mod_build(
        &shared.http,
        &mods_dir,
        entry.file_name.as_deref(),
        Some(entry.source.as_str()),
        Some(previous_key.as_str()),
        &build,
        &entry.name,
    ))?;
    let mut store = shared.store.lock().map_err(|_| "state lock poisoned")?;
    store.snapshot_profile(
        &profile_id,
        &format!("Changed {} to {}", entry.name, build.version_number),
    );
    if let Some(target) = store
        .profile_mut(&profile_id)
        .and_then(|profile| profile.mods.iter_mut().find(|item| item.id == entry.id))
    {
        apply_build(target, &build, file_name);
    }
    save(shared, &store)?;
    drop(store);
    notify(shared);
    Ok(json!({
        "updated": true,
        "name": entry.name,
        "modId": entry.id,
        "version": build.version_number,
        "versionId": build.id,
        "profileId": profile_id,
    }))
}

fn list_mod_versions_tool(shared: &McpShared, args: &Value) -> Result<Value, String> {
    let project = argument(args, "project")?;
    let source = text(args.get("source")).unwrap_or_else(|| "modrinth".into());
    let (loader, minecraft) = {
        let store = shared.store.lock().map_err(|_| "state lock poisoned")?;
        if text(args.get("profileId")).is_some() || text(args.get("profile")).is_some() {
            let id = profile_id(&store, args, false)?;
            let profile = store.profile(&id).ok_or("profile not found")?;
            (profile.loader.clone(), profile.minecraft.clone())
        } else {
            (
                text(args.get("loader")).unwrap_or_else(|| "fabric".into()),
                text(args.get("minecraft")).unwrap_or_else(|| "1.21.1".into()),
            )
        }
    };
    let mut versions = if source.eq_ignore_ascii_case("curseforge") {
        let key = curseforge_key(shared);
        let project_id = if project.chars().all(|character| character.is_ascii_digit()) {
            project.clone()
        } else {
            shared
                .rt
                .block_on(curseforge::project_by_slug(&shared.http, &key, &project))?
                .map(|hit| hit.project_id)
                .ok_or_else(|| format!("no CurseForge project matched '{project}'"))?
        };
        shared.rt.block_on(curseforge::files(
            &shared.http,
            &key,
            &project_id,
            &loader,
            &minecraft,
        ))?
    } else {
        shared
            .rt
            .block_on(modrinth::versions_for(
                &shared.http,
                &project,
                &loader,
                &minecraft,
            ))?
    };
    versions.sort_by(|a, b| b.date_published.cmp(&a.date_published));
    versions.truncate(30);
    Ok(json!({
        "project": project,
        "source": source,
        "loader": loader,
        "minecraft": minecraft,
        "versions": versions
            .iter()
            .map(|version| json!({
                "id": version.id,
                "projectId": version.project_id,
                "name": version.name,
                "version": version.version_number,
                "type": version.version_type,
                "loaders": version.loaders,
                "gameVersions": version.game_versions,
                "fileName": version.file.as_ref().map(|file| file.filename.clone()),
                "datePublished": version.date_published,
            }))
            .collect::<Vec<_>>(),
    }))
}

fn create_preset_tool(shared: &McpShared, args: &Value) -> Result<Value, String> {
    let specs = match args.get("mods") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(items)) => items.clone(),
        Some(_) => return Err("mods must be an array".into()),
    };
    let draft = preset_draft(args)?;
    let mut resolved = Vec::new();
    let mut skipped = Vec::new();
    if !specs.is_empty() {
        let key = curseforge_key(shared);
        for spec in specs {
            match shared
                .rt
                .block_on(resolve_preset_entry(&shared.http, &key, &draft, &spec))
            {
                Ok(entry) => resolved.push(entry),
                Err(error) => skipped.push(json!({ "mod": spec, "error": error })),
            }
        }
    }
    // One save for the whole pack: a 30-mod preset used to rewrite the store
    // (and emit state-changed) once per mod.
    let (preset, added) = write_store(shared, |store, _| {
        let mut preset = create_preset_in(store, args)?;
        let before = preset.mods.len();
        for entry in resolved {
            preset = upsert_preset_mod(store, &preset.id, entry)?;
        }
        let added = preset.mods.len().saturating_sub(before);
        Ok((preset, added))
    })?;
    let mut out = json!({ "addedMods": added, "skipped": skipped });
    if let Some(map) = out.as_object_mut() {
        map.insert("presetId".into(), json!(preset.id));
        map.insert("name".into(), json!(preset.name));
        map.insert("preset".into(), preset_json(&preset, true));
    }
    Ok(out)
}

fn add_preset_mod_tool(shared: &McpShared, args: &Value) -> Result<Value, String> {
    let preset = read_store(shared, |store| find_preset(store, args))?;
    if preset.source == "seed" {
        return Err(
            "built-in presets can't be edited — use duplicate_preset to make your own copy".into(),
        );
    }
    let key = curseforge_key(shared);
    let entry = shared
        .rt
        .block_on(resolve_preset_entry(&shared.http, &key, &preset, args))?;
    let preset_id = preset.id.clone();
    let updated =
        write_store(shared, |store, _| upsert_preset_mod(store, &preset_id, entry))?;
    Ok(json!({
        "added": true,
        "presetId": updated.id,
        "modCount": updated.mods.len(),
        "preset": preset_json(&updated, false),
    }))
}

fn upload_skin_tool(shared: &McpShared, args: &Value) -> Result<Value, String> {
    let path = argument(args, "path")?;
    // Resolve the account first: an offline account gets the "sign in with
    // Microsoft" answer even when the path is wrong, which is the real blocker.
    let id = read_store(shared, |store| account_id(store, args, true))?;
    let slim = flag(args, "slim").unwrap_or(false);
    shared.rt.block_on(crate::upload_account_skin(
        &shared.app,
        &shared.dir,
        &shared.http,
        &shared.store,
        &id,
        &path,
        slim,
    ))?;
    notify(shared);
    Ok(json!({
        "uploaded": true,
        "accountId": id,
        "slim": slim,
        "path": path,
    }))
}

fn refresh_skin_tool(shared: &McpShared, args: &Value) -> Result<Value, String> {
    let id = read_store(shared, |store| account_id(store, args, true))?;
    let kind = read_store(shared, |store| {
        Ok(store
            .account(&id)
            .map(|account| account.kind.clone())
            .unwrap_or_default())
    })?;
    if kind != "msa" {
        return Ok(json!({
            "refreshed": false,
            "changed": false,
            "skipped": "offline account has no Mojang profile",
            "accountId": id,
        }));
    }
    let changed = shared
        .rt
        .block_on(crate::refresh_account_skin(
            &shared.http,
            &shared.dir,
            &shared.store,
            &id,
        ))?;
    if changed {
        notify(shared);
    }
    Ok(json!({ "refreshed": true, "changed": changed, "accountId": id }))
}

fn ping_servers_tool(shared: &McpShared) -> Result<Value, String> {
    let servers = read_store(shared, |store| {
        Ok(store
            .servers
            .iter()
            .map(|server| (server.id.clone(), server.address.clone()))
            .collect::<Vec<_>>())
    })?;
    if servers.is_empty() {
        return Ok(json!([]));
    }
    let statuses = shared.rt.block_on(async move {
        tokio::task::spawn_blocking(move || crate::ping::query_many(servers))
            .await
            .map_err(|error| format!("ping task failed: {error}"))
    })?;
    Ok(json!(statuses))
}

fn get_status_tool(shared: &McpShared) -> Result<Value, String> {
    read_store(shared, |store| {
        let active_profile = store
            .active_profile
            .as_deref()
            .and_then(|id| store.profile(id))
            .map(|profile| {
                json!({
                    "id": profile.id,
                    "name": profile.name,
                    "loader": profile.loader,
                    "minecraft": profile.minecraft,
                })
            });
        let active_account = store
            .active_account
            .as_deref()
            .and_then(|id| store.account(id))
            .map(|account| {
                json!({
                    "id": account.id,
                    "name": account.name,
                    "uuid": account.uuid,
                    "kind": account.kind,
                })
            });
        let running: Vec<Value> = store
            .profiles
            .iter()
            .filter(|profile| profile.running)
            .map(|profile| json!({ "id": profile.id, "name": profile.name }))
            .collect();
        Ok(json!({
            "version": env!("CARGO_PKG_VERSION"),
            "profiles": store.profiles.len(),
            "presets": store.presets.len(),
            "servers": store.servers.len(),
            "accounts": store.accounts.len(),
            "activeProfileId": store.active_profile,
            "activeProfile": active_profile,
            "activeAccountId": store.active_account,
            "activeAccount": active_account,
            "runningProfiles": running,
            "dataDir": shared.dir.display().to_string(),
            "mcp": {
                "enabled": store.settings.mcp_enabled,
                "port": store.settings.mcp_port,
                "tools": tool_count(),
            },
        }))
    })
}

fn tool_call(shared: &McpShared, name: &str, args: &Value) -> Result<Value, String> {
    match name {
        "list_profiles" => read_store(shared, |store| {
            Ok(json!(store
                .profiles
                .iter()
                .map(|profile| profile_json(profile, false))
                .collect::<Vec<_>>()))
        }),
        "get_profile" => read_store(shared, |store| {
            let id = profile_id(store, args, true)?;
            let profile = store.profile(&id).ok_or("profile not found")?;
            Ok(profile_json(profile, true))
        }),
        "create_profile" => {
            let profile = write_store(shared, |store, _| create_profile_in(store, args))?;
            Ok(profile_json(&profile, true))
        }
        "update_profile" => {
            let profile = write_store(shared, |store, dir| update_profile_in(store, dir, args))?;
            Ok(profile_json(&profile, true))
        }
        "delete_profile" => {
            let delete_files = flag(args, "deleteFiles").unwrap_or(false);
            let profile = write_store(shared, |store, _| delete_profile_in(store, args))?;
            if delete_files {
                let instance = mc::instance_dir(&shared.dir, &profile);
                let _ = std::fs::remove_dir_all(instance);
            }
            Ok(json!({
                "deleted": profile.name,
                "profileId": profile.id,
                "filesDeleted": delete_files,
            }))
        }
        "duplicate_profile" => {
            let profile = write_store(shared, |store, _| duplicate_profile_in(store, args))?;
            Ok(profile_json(&profile, true))
        }
        "set_active_profile" => write_store(shared, |store, _| set_active_profile_in(store, args)),
        "add_mod" => add_mod_tool(shared, args),
        "remove_mod" => remove_mod_tool(shared, args),
        "set_mod_version" => set_mod_version_tool(shared, args),
        "list_mod_versions" => list_mod_versions_tool(shared, args),
        "list_presets" => read_store(shared, |store| {
            Ok(json!(store
                .presets
                .iter()
                .map(|preset| preset_json(preset, false))
                .collect::<Vec<_>>()))
        }),
        "get_preset" => read_store(shared, |store| {
            let preset = find_preset(store, args)?;
            Ok(preset_json(&preset, true))
        }),
        "create_preset" => create_preset_tool(shared, args),
        "update_preset" => {
            let preset = write_store(shared, |store, _| update_preset_in(store, args))?;
            Ok(preset_json(&preset, true))
        }
        "delete_preset" => {
            let preset = write_store(shared, |store, _| delete_preset_in(store, args))?;
            Ok(json!({ "deleted": preset.name, "presetId": preset.id }))
        }
        "duplicate_preset" => {
            let preset = write_store(shared, |store, _| duplicate_preset_in(store, args))?;
            Ok(preset_json(&preset, true))
        }
        "add_preset_mod" => add_preset_mod_tool(shared, args),
        "remove_preset_mod" => {
            let key = argument(args, "name")?;
            let (preset, removed) =
                write_store(shared, |store, _| remove_preset_mod_in(store, args))?;
            Ok(json!({
                "removed": key,
                "removedMods": removed,
                "presetId": preset.id,
                "modCount": preset.mods.len(),
                "preset": preset_json(&preset, false),
            }))
        }
        "apply_preset" => write_store(shared, |store, dir| apply_preset_in(store, dir, args)),
        "preset_diff" => read_store(shared, |store| {
            let a = argument(args, "a")?;
            let b = argument(args, "b")?;
            let preset_a = preset_by_key(store, &a)
                .ok_or_else(|| format!("no preset '{a}' (use list_presets)"))?;
            let preset_b = preset_by_key(store, &b)
                .ok_or_else(|| format!("no preset '{b}' (use list_presets)"))?;
            Ok(json!(modrinth::diff_presets(&preset_a, &preset_b)))
        }),
        "list_accounts" => read_store(shared, |store| {
            Ok(json!(store
                .accounts
                .iter()
                .map(|account| account_json(account, store.active_account.as_deref()))
                .collect::<Vec<_>>()))
        }),
        "set_active_account" => write_store(shared, |store, _| set_active_account_in(store, args)),
        "add_offline_account" => {
            let account =
                write_store(shared, |store, _| add_offline_account_in(store, args))?;
            Ok(account_json(&account, Some(account.id.as_str())))
        }
        "remove_account" => {
            let account = write_store(shared, |store, _| remove_account_in(store, args))?;
            Ok(json!({ "removed": account.name, "accountId": account.id }))
        }
        "upload_skin" => upload_skin_tool(shared, args),
        "refresh_skin" => refresh_skin_tool(shared, args),
        "list_servers" => read_store(shared, |store| {
            Ok(json!(store
                .servers
                .iter()
                .map(|server| server_json(server, store))
                .collect::<Vec<_>>()))
        }),
        "add_server" => {
            let server = write_store(shared, |store, _| add_server_in(store, args))?;
            read_store(shared, |store| Ok(server_json(&server, store)))
        }
        "update_server" => {
            let server = write_store(shared, |store, _| update_server_in(store, args))?;
            read_store(shared, |store| Ok(server_json(&server, store)))
        }
        "remove_server" => {
            let server = write_store(shared, |store, _| remove_server_in(store, args))?;
            Ok(json!({
                "removed": server.name,
                "serverId": server.id,
                "address": server.address,
            }))
        }
        "ping_servers" => ping_servers_tool(shared),
        "get_settings" => read_store(shared, |store| Ok(settings_json(&store.settings))),
        "update_settings" => write_store(shared, |store, _| update_settings_in(store, args)),
        "get_status" => get_status_tool(shared),
        other => Err(format!("unknown tool: {other}")),
    }
}

// ---------------------------------------------------------------------------
// HTTP / JSON-RPC
// ---------------------------------------------------------------------------

fn text_response(id: Value, value: Value) -> Value {
    let text = serde_json::to_string_pretty(&value).unwrap_or_else(|_| "{}".into());
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": {
            "content": [{ "type": "text", "text": text }],
            "isError": false
        }
    })
}

fn error_response(id: Value, message: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": {
            "content": [{ "type": "text", "text": message }],
            "isError": true
        }
    })
}

fn dispatch(shared: &McpShared, request: &Value) -> Option<Value> {
    let method = request.get("method").and_then(|m| m.as_str()).unwrap_or("");
    let id = request.get("id").cloned().unwrap_or(Value::Null);
    match method {
        "initialize" => Some(json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": {
                "protocolVersion": "2024-11-05",
                "capabilities": { "tools": { "listChanged": false } },
                "serverInfo": { "name": "weave-launcher", "version": env!("CARGO_PKG_VERSION") }
            }
        })),
        "notifications/initialized" | "initialized" => None,
        "ping" => Some(json!({ "jsonrpc": "2.0", "id": id, "result": {} })),
        "tools/list" => Some(json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": { "tools": tool_definitions() }
        })),
        "tools/call" => {
            let params = request.get("params").cloned().unwrap_or(Value::Null);
            let name = params.get("name").and_then(|n| n.as_str()).unwrap_or("");
            let args = params.get("arguments").cloned().unwrap_or(json!({}));
            Some(match tool_call(shared, name, &args) {
                Ok(value) => text_response(id, value),
                Err(message) => error_response(id, &message),
            })
        }
        _ => Some(json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": { "code": -32601, "message": format!("method not found: {method}") }
        })),
    }
}

pub fn start(
    shared: Arc<McpShared>,
    port: u16,
    token: String,
    runtime: tokio::runtime::Runtime,
) -> Result<McpHandle, String> {
    let mut bound = None;
    let mut last_error = String::new();
    for _ in 0..10 {
        match tiny_http::Server::http(("127.0.0.1", port)) {
            Ok(server) => {
                bound = Some(server);
                break;
            }
            Err(error) => {
                last_error = error.to_string();
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
        }
    }
    let server = bound.ok_or_else(|| {
        format!("MCP server could not bind 127.0.0.1:{port}: {last_error}")
    })?;
    let stop = Arc::new(Mutex::new(false));
    let stop_flag = stop.clone();
    let token = Arc::new(Mutex::new(token));
    let thread_token = token.clone();
    let (done_tx, done) = std::sync::mpsc::channel();

    std::thread::spawn(move || {
        loop {
            if stop_flag.lock().map(|s| *s).unwrap_or(true) {
                break;
            }
            let request = match server.recv_timeout(std::time::Duration::from_millis(400)) {
                Ok(Some(request)) => request,
                Ok(None) => continue,
                Err(_) => break,
            };
            let current = thread_token
                .lock()
                .map(|token| token.clone())
                .unwrap_or_default();
            handle_request(&shared, request, &current);
        }
        let _ = server.unblock();
        // Release the socket before signalling the waiter; otherwise a restart
        // can still see EADDRINUSE for the instant between the send and drop.
        drop(server);
        let _ = done_tx.send(());
    });

    Ok(McpHandle {
        stop,
        token,
        done,
        _runtime: runtime,
    })
}

fn handle_request(shared: &McpShared, mut request: tiny_http::Request, token: &str) {
    let authorized = request
        .headers()
        .iter()
        .filter(|h| h.field.equiv("Authorization"))
        .any(|h| h.value.as_str().trim() == format!("Bearer {token}"))
        || request.url().contains(&format!("token={token}"));
    if !authorized {
        let _ = request.respond(
            tiny_http::Response::from_string("unauthorized").with_status_code(401),
        );
        return;
    }
    if request.method() != &tiny_http::Method::Post {
        let _ = request.respond(tiny_http::Response::from_string("use POST").with_status_code(405));
        return;
    }
    let mut raw = Vec::new();
    if std::io::Read::read_to_end(request.as_reader(), &mut raw).is_err() {
        let _ = request
            .respond(tiny_http::Response::from_string("unreadable body").with_status_code(400));
        return;
    }
    let body = String::from_utf8_lossy(&raw).to_string();
    let Ok(payload) = serde_json::from_str::<Value>(&body) else {
        let _ = request
            .respond(tiny_http::Response::from_string("invalid json").with_status_code(400));
        return;
    };

    let response = if let Value::Array(items) = payload {
        let responses: Vec<Value> = items.iter().filter_map(|item| dispatch(shared, item)).collect();
        if responses.is_empty() {
            None
        } else {
            Some(Value::Array(responses))
        }
    } else {
        dispatch(shared, &payload)
    };

    match response {
        Some(value) => {
            let text = serde_json::to_string(&value).unwrap_or_else(|_| "{}".into());
            let header = tiny_http::Header::from_bytes(&b"Content-Type"[..], &b"application/json"[..])
                .expect("static header");
            let _ = request.respond(
                tiny_http::Response::from_string(text)
                    .with_status_code(200)
                    .with_header(header),
            );
        }
        None => {
            let _ = request.respond(tiny_http::Response::empty(202));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_dir() -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "weave-mcp-{}-{}",
            std::process::id(),
            new_id()
        ));
        std::fs::create_dir_all(&dir).expect("temp dir");
        dir
    }

    fn profile_store() -> Store {
        let mut store = Store::default();
        store.profiles.push(Profile {
            id: "p-1".into(),
            folder: "Test".into(),
            name: "Test".into(),
            loader: "fabric".into(),
            minecraft: "1.21.1".into(),
            memory_mb: 2048,
            ..Profile::default()
        });
        store.active_profile = Some("p-1".into());
        store
    }

    #[test]
    fn the_tool_list_is_unique_and_covers_every_area() {
        let tools = tool_definitions();
        let list = tools.as_array().expect("array");
        let mut names = HashSet::new();
        for tool in list {
            let name = tool["name"].as_str().expect("name");
            assert!(names.insert(name.to_string()), "duplicate tool {name}");
            assert!(
                !tool["description"].as_str().unwrap_or("").is_empty(),
                "{name} has no description"
            );
            assert_eq!(tool["inputSchema"]["type"], "object");
        }
        for expected in [
            "create_profile",
            "update_profile",
            "create_preset",
            "update_preset",
            "add_preset_mod",
            "upload_skin",
            "add_server",
            "update_settings",
        ] {
            assert!(names.contains(expected), "missing {expected}");
        }
        // The instructions in Settings are generated from this list.
        assert_eq!(tool_count(), list.len());
        assert!(tools_overview().1.lines().count() == list.len());
    }

    #[test]
    fn built_in_presets_are_read_only() {
        let mut store = Store::default();
        store.presets.push(Preset {
            id: "seed-pack".into(),
            name: "Built-in".into(),
            source: "seed".into(),
            loader: "fabric".into(),
            minecraft: "1.21.1".into(),
            ..Preset::default()
        });
        assert!(update_preset_in(&mut store, &json!({ "presetId": "seed-pack", "name": "No" }))
            .is_err());
        assert!(delete_preset_in(&mut store, &json!({ "presetId": "seed-pack" })).is_err());
        assert!(remove_preset_mod_in(
            &mut store,
            &json!({ "presetId": "seed-pack", "name": "Sodium" })
        )
        .is_err());
        let copy = duplicate_preset_in(
            &mut store,
            &json!({ "presetId": "seed-pack", "name": "Mine" }),
        )
        .expect("duplicate");
        assert_eq!(copy.source, "user");
        assert_eq!(copy.name, "Mine");
        assert_ne!(copy.id, "seed-pack");
    }

    #[test]
    fn custom_presets_round_trip_with_pinned_mods() {
        let mut store = Store::default();
        let preset = create_preset_in(
            &mut store,
            &json!({
                "name": "Friends pack",
                "loader": "neoforge",
                "minecraft": "1.21.1",
                "description": "small"
            }),
        )
        .expect("create");
        assert_eq!(preset.source, "user");
        assert_eq!(preset.loader, "neoforge");

        let entry = PresetMod {
            name: "sodium".into(),
            title: "Sodium".into(),
            source: "modrinth".into(),
            slug: Some("sodium".into()),
            version_id: Some("v1".into()),
            ..PresetMod::default()
        };
        let stored = upsert_preset_mod(&mut store, &preset.id, entry.clone()).expect("add");
        assert_eq!(stored.mods.len(), 1);
        assert!(stored.updated >= preset.updated);

        let mut changed = entry.clone();
        changed.version_id = Some("v2".into());
        let stored = upsert_preset_mod(&mut store, &preset.id, changed).expect("replace");
        assert_eq!(stored.mods.len(), 1, "one jar per project");
        assert_eq!(stored.mods[0].version_id.as_deref(), Some("v2"));

        let (stored, removed) = remove_preset_mod_in(
            &mut store,
            &json!({ "presetId": preset.id, "name": "sodium" }),
        )
        .expect("remove");
        assert_eq!(removed, 1);
        assert!(stored.mods.is_empty());

        store.profiles.push(Profile {
            preset_id: Some(preset.id.clone()),
            ..Profile::default()
        });
        delete_preset_in(&mut store, &json!({ "presetId": preset.id })).expect("delete");
        assert!(store.presets.is_empty());
        assert!(store.profiles[0].preset_id.is_none(), "dangling link cleared");
    }

    #[test]
    fn creating_a_profile_with_an_unknown_preset_fails() {
        let mut store = Store::default();
        assert!(create_profile_in(
            &mut store,
            &json!({ "name": "Broken", "presetId": "does-not-exist" })
        )
        .is_err());
        let profile = create_profile_in(
            &mut store,
            &json!({ "name": "Fine", "loader": "vanilla", "minecraft": "1.21.6" }),
        )
        .expect("create");
        assert_eq!(profile.loader, "vanilla");
        assert_eq!(store.active_profile.as_deref(), Some(profile.id.as_str()));
    }

    #[test]
    fn updating_a_profile_keeps_history_and_moves_the_folder() {
        let dir = test_dir();
        let mut store = profile_store();
        store.profiles[0].created = 42;
        store.profiles[0].playtime_seconds = 99;
        store.profiles[0].ignored_preflight_errors = 3;
        std::fs::create_dir_all(dir.join("instances").join("Test")).expect("instances");

        let updated = update_profile_in(
            &mut store,
            &dir,
            &json!({
                "profileId": "p-1",
                "name": "Brand new",
                "memoryMb": 999999,
                "pinned": true
            }),
        )
        .expect("update");
        assert_eq!(updated.created, 42);
        assert_eq!(updated.playtime_seconds, 99);
        assert_eq!(updated.ignored_preflight_errors, 3);
        assert!(updated.pinned);
        assert!(updated.memory_mb <= crate::memory_ceiling_mb());
        assert_ne!(updated.folder, "Test");
        assert!(dir.join("instances").join(&updated.folder).exists());
        assert_eq!(store.profiles[0].name, "Brand new");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn updating_a_profile_rejects_unknown_loaders_and_deletes_need_a_stopped_game() {
        let dir = test_dir();
        let mut store = profile_store();
        assert!(update_profile_in(&mut store, &dir, &json!({ "profileId": "p-1", "loader": "forge" }))
            .is_err());
        store.profiles[0].running = true;
        assert!(delete_profile_in(&mut store, &json!({ "profileId": "p-1" })).is_err());
        assert_eq!(store.profiles.len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn duplicate_profile_is_independent() {
        let mut store = profile_store();
        store.profiles[0].mods.push(ProfileMod {
            id: "m-1".into(),
            name: "Sodium".into(),
            slug: Some("sodium".into()),
            ..ProfileMod::default()
        });
        let copy = duplicate_profile_in(&mut store, &json!({ "profileId": "p-1", "name": "Second" }))
            .expect("copy");
        assert_eq!(copy.name, "Second");
        assert_eq!(copy.mods.len(), 1);
        assert_ne!(copy.id, "p-1");
        assert_ne!(copy.mods[0].id, "m-1");
        assert!(!copy.pinned);
        assert_eq!(store.profiles.len(), 2);
    }

    #[test]
    fn profiles_can_be_found_by_name_case_insensitively() {
        let store = profile_store();
        assert_eq!(
            profile_id(&store, &json!({ "profile": "test" }), false).expect("found"),
            "p-1"
        );
        assert!(profile_id(&store, &json!({}), true).is_ok());
        assert!(profile_id(&store, &json!({}), false).is_err());
    }

    #[test]
    fn servers_can_be_added_edited_and_removed() {
        let mut store = profile_store();
        let server = add_server_in(
            &mut store,
            &json!({ "name": "SMP", "address": "play.example.net", "note": "friends" }),
        )
        .expect("add");
        assert_eq!(server.profile_id.as_deref(), Some("p-1"));
        assert_eq!(store.servers.len(), 1);

        let updated = update_server_in(
            &mut store,
            &json!({ "serverId": server.id, "name": "SMP 2", "profileId": "" }),
        )
        .expect("update");
        assert_eq!(updated.name, "SMP 2");
        assert!(updated.profile_id.is_none());
        assert_eq!(updated.note.as_deref(), Some("friends"));

        let found = find_server(&store, &json!({ "address": "play.example.net" })).expect("find");
        assert_eq!(found.id, server.id);
        remove_server_in(&mut store, &json!({ "serverId": server.id })).expect("remove");
        assert!(store.servers.is_empty());
    }

    #[test]
    fn offline_accounts_switch_and_remove() {
        let mut store = Store::default();
        let account = add_offline_account_in(&mut store, &json!({ "name": "Weave" }))
            .expect("add");
        assert_eq!(store.active_account.as_deref(), Some(account.id.as_str()));
        assert_eq!(account.kind, "offline");

        set_active_account_in(&mut store, &json!({ "accountId": "" })).expect("clear");
        assert!(store.active_account.is_none());

        remove_account_in(&mut store, &json!({ "accountId": account.id })).expect("remove");
        assert!(store.accounts.is_empty());
        assert!(remove_account_in(&mut store, &json!({ "accountId": account.id })).is_err());
    }

    #[test]
    fn settings_are_validated_and_clamped() {
        let mut store = Store::default();
        let updated = update_settings_in(
            &mut store,
            &json!({
                "memoryMb": 1,
                "downloadConcurrency": 99,
                "accentColor": "#aabbcc",
                "developerMode": true
            }),
        )
        .expect("update");
        assert_eq!(updated["accentColor"].as_str(), Some("#AABBCC"));
        assert_eq!(updated["downloadConcurrency"].as_u64(), Some(12));
        assert!(updated["memoryMb"].as_u64().unwrap() >= 512);
        assert_eq!(updated["developerMode"].as_bool(), Some(true));
        assert!(update_settings_in(&mut store, &json!({ "accentColor": "blue" })).is_err());
    }

    #[test]
    fn applying_a_preset_pins_mods_and_resets_the_install() {
        let dir = test_dir();
        let mut store = profile_store();
        store.presets.push(Preset {
            id: "pack".into(),
            name: "Pack".into(),
            source: "user".into(),
            loader: "neoforge".into(),
            minecraft: "1.21.1".into(),
            mods: vec![PresetMod {
                name: "sodium".into(),
                title: "Sodium".into(),
                source: "modrinth".into(),
                slug: Some("sodium".into()),
                version_id: Some("build-1".into()),
                ..PresetMod::default()
            }],
            ..Preset::default()
        });
        store.profiles[0].installed = true;
        let value = apply_preset_in(
            &mut store,
            &dir,
            &json!({ "profileId": "p-1", "presetId": "pack" }),
        )
        .expect("apply");
        assert_eq!(value["mods"].as_u64(), Some(1));
        assert_eq!(store.profiles[0].loader, "neoforge");
        assert_eq!(store.profiles[0].preset_id.as_deref(), Some("pack"));
        assert_eq!(store.profiles[0].mods.len(), 1);
        assert!(store.profiles[0].mods[0].from_preset);
        assert_eq!(store.profiles[0].mods[0].version_id.as_deref(), Some("build-1"));
        assert!(!store.profiles[0].installed);
        assert_eq!(store.snapshots_for("p-1").len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn offline_accounts_never_replace_a_microsoft_account() {
        let mut store = Store::default();
        store.accounts.push(Account {
            id: "msa-1".into(),
            name: "Weave".into(),
            kind: "msa".into(),
            access_token: Some("token".into()),
            refresh_token: Some("refresh".into()),
            ..Account::default()
        });
        let error = add_offline_account_in(&mut store, &json!({ "name": "Weave" }))
            .expect_err("msa names are protected");
        assert!(error.contains("Microsoft account"), "{error}");
        assert_eq!(store.accounts.len(), 1);
        assert_eq!(store.accounts[0].kind, "msa");
        assert_eq!(store.accounts[0].access_token.as_deref(), Some("token"));

        assert!(add_offline_account_in(&mut store, &json!({ "name": "ab" })).is_err());
        let account = add_offline_account_in(&mut store, &json!({ "name": "Weave2" }))
            .expect("offline add");
        assert_eq!(account.kind, "offline");
        assert_eq!(store.accounts.len(), 2);
        assert_eq!(store.active_account.as_deref(), Some(account.id.as_str()));
    }

    #[test]
    fn renaming_a_never_launched_profile_adopts_the_new_folder() {
        let dir = test_dir();
        let mut store = profile_store();
        assert!(!dir.join("instances").join("Test").exists());
        let updated = update_profile_in(
            &mut store,
            &dir,
            &json!({ "profileId": "p-1", "name": "Fresh name" }),
        )
        .expect("rename");
        assert_eq!(updated.folder, "Fresh name");
        assert!(!dir.join("instances").join("Test").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn presets_with_pinned_mods_cannot_be_retargeted() {
        let mut store = Store::default();
        let preset = create_preset_in(
            &mut store,
            &json!({ "name": "Pinned", "loader": "fabric", "minecraft": "1.21.1" }),
        )
        .expect("create");
        upsert_preset_mod(
            &mut store,
            &preset.id,
            PresetMod {
                name: "sodium".into(),
                title: "Sodium".into(),
                source: "modrinth".into(),
                slug: Some("sodium".into()),
                version_id: Some("v1".into()),
                ..PresetMod::default()
            },
        )
        .expect("mod");
        let error = update_preset_in(
            &mut store,
            &json!({ "presetId": preset.id, "minecraft": "1.20.1" }),
        )
        .expect_err("retarget must be refused");
        assert!(error.contains("pinned mods"), "{error}");
        let renamed = update_preset_in(
            &mut store,
            &json!({ "presetId": preset.id, "name": "Still 1.21.1", "description": "ok" }),
        )
        .expect("metadata edit");
        assert_eq!(renamed.name, "Still 1.21.1");
        assert_eq!(renamed.minecraft, "1.21.1");
    }

    #[test]
    fn profile_summaries_use_a_mod_count_and_detail_uses_entries() {
        let mut store = profile_store();
        store.profiles[0].mods.push(ProfileMod {
            name: "Sodium".into(),
            ..ProfileMod::default()
        });
        let summary = profile_json(&store.profiles[0], false);
        assert!(summary.get("mods").is_none(), "summary must not reuse the mods key");
        assert_eq!(summary["modCount"].as_u64(), Some(1));
        let full = profile_json(&store.profiles[0], true);
        assert!(full["mods"].is_array());
        assert_eq!(full["mods"].as_array().map(Vec::len), Some(1));
    }

    #[test]
    fn creating_a_profile_from_a_preset_rejects_a_conflicting_target() {
        let mut store = Store::default();
        store.presets.push(Preset {
            id: "pack".into(),
            name: "Pack".into(),
            source: "seed".into(),
            loader: "fabric".into(),
            minecraft: "1.21.1".into(),
            ..Preset::default()
        });
        let error = create_profile_in(
            &mut store,
            &json!({ "name": "Bad", "presetId": "pack", "loader": "neoforge" }),
        )
        .expect_err("conflicting loader");
        assert!(error.contains("preset"), "{error}");
        assert!(store.profiles.is_empty());
        let profile = create_profile_in(
            &mut store,
            &json!({
                "name": "Good",
                "presetId": "pack",
                "loader": "fabric",
                "minecraft": "1.21.1"
            }),
        )
        .expect("matching target");
        assert_eq!(profile.loader, "fabric");
        assert_eq!(profile.preset_id.as_deref(), Some("pack"));
    }

    #[test]
    fn a_preset_backed_profile_cannot_be_retargeted() {
        let dir = test_dir();
        let mut store = Store::default();
        store.presets.push(Preset {
            id: "pack".into(),
            name: "Pack".into(),
            source: "user".into(),
            loader: "fabric".into(),
            minecraft: "1.21.1".into(),
            ..Preset::default()
        });
        let profile = create_profile_in(
            &mut store,
            &json!({ "name": "Preset profile", "presetId": "pack" }),
        )
        .expect("create");
        let error = update_profile_in(
            &mut store,
            &dir,
            &json!({ "profileId": profile.id, "loader": "neoforge" }),
        )
        .expect_err("preset target must win");
        assert!(error.contains("preset"), "{error}");
        assert_eq!(store.profiles[0].loader, "fabric");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn swapping_a_build_clears_a_direct_download_url() {
        let mut entry = ProfileMod {
            source: "modrinth".into(),
            url: Some("https://cdn.example/old.jar".into()),
            version_id: Some("old".into()),
            ..ProfileMod::default()
        };
        let build = modrinth::ModVersion {
            id: "new".into(),
            project_id: "project".into(),
            name: "Sodium".into(),
            version_number: "1.2".into(),
            version_type: "release".into(),
            loaders: vec!["fabric".into()],
            game_versions: vec!["1.21.1".into()],
            date_published: String::new(),
            file: None,
            dependencies: Vec::new(),
            required_projects: Vec::new(),
            required_versions: Vec::new(),
        };
        apply_build(&mut entry, &build, "sodium-new.jar".into());
        assert_eq!(entry.version_id.as_deref(), Some("new"));
        assert_eq!(entry.file_name.as_deref(), Some("sodium-new.jar"));
        assert!(entry.url.is_none(), "a url would bypass pinned installs");
    }

    #[test]
    fn a_pinned_curseforge_file_must_match_the_profile() {
        let build = modrinth::ModVersion {
            id: "42".into(),
            project_id: "238222".into(),
            name: "JEI".into(),
            version_number: "19.0.0".into(),
            version_type: "release".into(),
            loaders: vec!["forge".into()],
            game_versions: vec!["1.21.1".into()],
            date_published: String::new(),
            file: None,
            dependencies: Vec::new(),
            required_projects: Vec::new(),
            required_versions: Vec::new(),
        };
        assert!(check_curseforge_build(&build, "fabric", "1.21.1").is_err());
        assert!(check_curseforge_build(&build, "forge", "1.21.1").is_ok());
        assert!(check_curseforge_build(&build, "forge", "1.20.1").is_err());
        let unknown = modrinth::ModVersion {
            loaders: Vec::new(),
            ..build
        };
        assert!(check_curseforge_build(&unknown, "fabric", "1.21.1").is_ok());
    }
}
