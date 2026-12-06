import { invoke } from "@tauri-apps/api/core";
import type {
  Account,
  Bootstrap,
  CrashInfo,
  DeviceStart,
  GameStarted,
  InstanceEntry,
  McpStatus,
  PreflightReport,
  ProfileSnapshot,
  ModUpdate,
  ModHit,
  ModVersion,
  QuarantinedJar,
  ScanReport,
  Preset,
  PresetDiffEntry,
  Profile,
  SearchPage,
  Server,
  ServerStatus,
  Session,
  SessionInstance,
  Settings,
  SkinBytes,
  SkinFile,
  SystemMemory,
} from "./types";

export const api = {
  bootstrap: () => invoke<Bootstrap>("bootstrap"),

  saveProfile: (profile: Profile) => invoke<Profile>("save_profile", { profile }),
  createProfile: (args: {
    name: string;
    loader?: string;
    minecraft?: string;
    presetId?: string;
    memoryMb?: number;
  }) => invoke<Profile>("create_profile", { args }),
  deleteProfile: (id: string) => invoke<void>("delete_profile", { id }),
  duplicateProfile: (id: string) => invoke<Profile>("duplicate_profile", { id }),
  setActiveProfile: (id: string | null) => invoke<void>("set_active_profile", { id }),
  setActiveAccount: (id: string | null) => invoke<void>("set_active_account", { id }),

  installProfile: (id: string) => invoke<Profile>("install_profile", { id }),
  launchProfile: (id: string, server?: string) =>
    invoke<GameStarted>("launch_profile", { id, server: server ?? null }),
  stopProfile: (id: string) => invoke<void>("stop_profile", { id }),
  readLog: (profileId: string) => invoke<string>("read_log", { profileId }),
  openLogWindow: (profileId: string) => invoke<void>("open_log_window", { profileId }),
  crashInfo: (profileId: string, runId?: string) =>
    invoke<CrashInfo>("crash_info", { profileId, runId: runId ?? null }),
  sessionInstances: () => invoke<SessionInstance[]>("session_instances"),
  sessionLog: (runId: string) => invoke<string>("session_log", { runId }),
  openInstancesWindow: () => invoke<void>("open_instances_window"),
  listInstance: (profileId: string, kind: string) =>
    invoke<InstanceEntry[]>("list_instance", { profileId, kind }),
  openInstanceFolder: (profileId: string, kind: string) =>
    invoke<void>("open_instance_folder", { profileId, kind }),
  syncLocalMods: (profileId: string) =>
    invoke<Profile>("sync_local_mods", { profileId }),
  importLocalMods: (profileId: string, paths: string[]) =>
    invoke<Profile>("import_local_mods", { profileId, paths }),
  importResource: (profileId: string, path: string) =>
    invoke<string>("import_resource", { profileId, path }),
  preflightProfile: (profileId: string) =>
    invoke<PreflightReport>("preflight_profile", { profileId }),
  fixPreflight: (profileId: string, issueId: string) =>
    invoke<PreflightReport>("fix_preflight", { profileId, issueId }),
  ignorePreflight: (profileId: string, errors: number, signature: string) =>
    invoke<Profile>("ignore_preflight", { profileId, errors, signature }),
  profileSnapshots: (profileId: string) =>
    invoke<ProfileSnapshot[]>("profile_snapshots", { profileId }),
  rollbackSnapshot: (profileId: string, snapshotId: string) =>
    invoke<Profile>("rollback_snapshot", { profileId, snapshotId }),
  uploadLog: (profileId: string, runId?: string) =>
    invoke<string>("upload_log", { profileId, runId: runId ?? null }),

  savePreset: (preset: Preset) => invoke<Preset>("save_preset", { preset }),
  addPresetMod: (
    presetId: string,
    source: string,
    name: string,
    title: string,
    slug: string | null,
    versionId: string | null,
    url: string | null,
    description: string | null,
  ) =>
    invoke<Preset>("add_preset_mod", {
      presetId,
      source,
      name,
      title,
      slug,
      versionId,
      url,
      description,
    }),
  removePresetMod: (presetId: string, name: string) =>
    invoke<Preset>("remove_preset_mod", { presetId, name }),
  deletePreset: (id: string) => invoke<void>("delete_preset", { id }),
  applyPreset: (profileId: string, presetId: string) =>
    invoke<Profile>("apply_preset", { profileId, presetId }),
  presetDiff: (a: string, b: string) => invoke<PresetDiffEntry[]>("preset_diff", { a, b }),
  refreshPreset: (id: string) => invoke<Preset>("refresh_preset", { id }),
  exportPreset: (id: string, path: string) => invoke<void>("export_preset", { id, path }),
  importPreset: (path: string) => invoke<Preset>("import_preset", { path }),

  searchMods: (query: string, loader: string, minecraft: string, offset = 0) =>
    invoke<SearchPage>("search_mods", { query, loader, minecraft, offset }),
  modVersions: (project: string, loader: string, minecraft: string) =>
    invoke<ModVersion[]>("mod_versions", { project, loader, minecraft }),
  addMod: (profileId: string, hit: ModHit) => invoke<Profile>("add_mod", { profileId, hit }),
  addModVersion: (profileId: string, hit: ModHit, version: ModVersion, source: string) =>
    invoke<Profile>("add_mod_version", { profileId, hit, version, source }),
  addModLatest: (profileId: string, hit: ModHit, source: string) =>
    invoke<Profile>("add_mod_latest", { profileId, hit, source }),
  checkModUpdates: (profileId: string) =>
    invoke<ModUpdate[]>("check_mod_updates", { profileId }),
  updateMod: (profileId: string, modId: string) =>
    invoke<Profile>("update_mod", { profileId, modId }),
  removeMod: (profileId: string, modId: string) =>
    invoke<Profile>("remove_mod", { profileId, modId }),
  toggleMod: (profileId: string, modId: string) =>
    invoke<Profile>("toggle_mod", { profileId, modId }),
  scanMods: (profileId: string, modId?: string) =>
    invoke<ScanReport>("scan_profile_mods", { profileId, modId: modId ?? null }),
  quarantinedMods: (profileId: string) =>
    invoke<QuarantinedJar[]>("quarantined_mods", { profileId }),
  restoreQuarantinedMod: (profileId: string, storedName: string) =>
    invoke<Profile>("restore_quarantined_mod", { profileId, storedName }),

  msaBegin: () => invoke<DeviceStart>("msa_begin"),
  msaPoll: (deviceCode: string) => invoke<Account | null>("msa_poll", { deviceCode }),
  addOfflineAccount: (name: string) => invoke<Account>("add_offline_account", { name }),
  removeAccount: (id: string) => invoke<void>("remove_account", { id }),

  addServer: (name: string, address: string) => invoke<Server>("add_server", { name, address }),
  removeServer: (id: string) => invoke<void>("remove_server", { id }),
  pingServers: () => invoke<ServerStatus[]>("ping_servers"),

  saveSettings: (settings: Settings) => invoke<Settings>("save_settings", { settings }),
  javaStatus: () => invoke<string | null>("java_status"),
  systemMemory: () => invoke<SystemMemory>("system_memory"),

  copyPreset: (id: string) => invoke<Preset>("copy_preset", { id }),
  setModVersion: (profileId: string, modId: string, versionId: string) =>
    invoke<Profile>("set_mod_version", { profileId, modId, versionId }),
  skinTexture: (accountId: string) => invoke<SkinBytes | null>("skin_texture", { accountId }),
  readSkinFile: (path: string) => invoke<SkinFile>("read_skin_file", { path }),
  savePlayerSkin: (accountId: string, path: string, slim: boolean) =>
    invoke<void>("save_player_skin", { accountId, path, slim }),
  refreshSkin: (accountId: string) => invoke<void>("refresh_skin", { accountId }),

  curseforgeSearch: (query: string, loader: string, minecraft: string, offset = 0) =>
    invoke<SearchPage>("curseforge_search", { query, loader, minecraft, offset }),
  curseforgeFiles: (project: string, loader: string, minecraft: string) =>
    invoke<ModVersion[]>("curseforge_files", { project, loader, minecraft }),
  searchPacks: (
    query: string,
    minecraft: string,
    kind: "resourcepack" | "shader",
    source: "modrinth" | "curseforge",
    offset = 0,
  ) =>
    invoke<SearchPage>("search_packs", { query, minecraft, offset, kind, source }),
  packVersions: (
    project: string,
    minecraft: string,
    kind: "resourcepack" | "shader",
    source: "modrinth" | "curseforge",
  ) => invoke<ModVersion[]>("pack_versions", { project, minecraft, kind, source }),
  installPackLatest: (
    profileId: string,
    hit: ModHit,
    kind: "resourcepack" | "shader",
    source: "modrinth" | "curseforge",
  ) => invoke<string>("install_pack_latest", { profileId, hit, kind, source }),
  installPackVersion: (
    profileId: string,
    hit: ModHit,
    version: ModVersion,
    kind: "resourcepack" | "shader",
  ) => invoke<string>("install_pack_version", { profileId, hit, version, kind }),
  curseforgeCheck: () => invoke<string>("curseforge_check"),
  loaderVersions: (loader: string, minecraft: string) =>
    invoke<string[]>("loader_versions", { loader, minecraft }),
  refreshModIcons: (profileId: string) =>
    invoke<Profile>("refresh_mod_icons", { profileId }),

  exportPack: (profileId: string, format: string, path: string, includeConfigs = true) =>
    invoke<string>("export_pack", { profileId, format, path, includeConfigs }),
  importPack: (path: string, name?: string) => invoke<Profile>("import_pack", { path, name }),

  openUrl: (url: string) => invoke<void>("open_url", { url }),
  openHosting: (service: "aternos" | "exaroton") => invoke<void>("open_hosting", { service }),

  setPresence: (details: string, context: string) =>
    invoke<void>("set_presence", { details, context }),

  mcpStatus: () => invoke<McpStatus>("mcp_status"),
  mcpToggle: (enabled: boolean) => invoke<McpStatus>("mcp_toggle", { enabled }),
  mcpRotateToken: () => invoke<McpStatus>("mcp_rotate_token"),
  mcpInstructions: () => invoke<string>("mcp_instructions"),
};

export type { Session };
