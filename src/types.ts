export type Loader = "vanilla" | "fabric" | "neoforge" | "weave";

export interface ProfileMod {
  id: string;
  name: string;
  source: string;
  slug: string | null;
  versionId: string | null;
  fileName: string | null;
  enabled: boolean;
  icon: string | null;
  url: string | null;
  version?: string | null;
  fromPreset?: boolean;
}

export interface Profile {
  id: string;
  folder: string;
  name: string;
  loader: Loader | string;
  loaderVersion: string | null;
  minecraft: string;
  memoryMb: number;
  jvmArgs: string;
  gameDir: string | null;
  javaPath: string | null;
  presetId: string | null;
  icon: string | null;
  pinned: boolean;
  created: number;
  lastPlayed: number | null;
  playtimeSeconds: number;
  mods: ProfileMod[];
  running: boolean;
  installed: boolean;
  ignoredPreflightErrors: number;
  ignoredPreflightSignature: string;
}

export interface PresetMod {
  name: string;
  title: string;
  source: string;
  slug: string | null;
  versionId: string | null;
  url: string | null;
  description?: string | null;
}

export interface Preset {
  id: string;
  family: string | null;
  name: string;
  loader: Loader | string;
  minecraft: string;
  description: string | null;
  mods: PresetMod[];
  isLatestTarget: boolean;
  source: string;
  updated: number;
}

export interface Account {
  id: string;
  name: string;
  uuid: string;
  kind: "msa" | "offline" | string;
  skinUrl: string | null;
  expired: boolean;
}

export interface Server {
  id: string;
  name: string;
  address: string;
  profileId: string | null;
  note: string | null;
}

export interface Session {
  profileId: string;
  started: number;
  ended: number;
  seconds: number;
}

export interface Settings {
  memoryMb: number;
  javaPath: string | null;
  mcpEnabled: boolean;
  mcpPort: number;
  mcpToken: string;
  closeOnLaunch: boolean;
  downloadConcurrency: number;
  curseforgeApiKey?: string | null;
  developerMode: boolean;
  accentColor: string;
  discordPresence: boolean;
}

export interface SystemMemory {
  totalMb: number;
  availableMb: number;
  maxMb: number;
  recommendedMb: number;
}

export interface SkinBytes {
  bytes: number[];
}

export interface SkinFile extends SkinBytes {
  width: number;
  height: number;
}

export interface Bootstrap {
  profiles: Profile[];
  presets: Preset[];
  accounts: Account[];
  activeProfile: string | null;
  activeAccount: string | null;
  servers: Server[];
  sessions: Session[];
  settings: Settings;
  dataDir: string;
}

export interface ServerStatus {
  id: string;
  online: boolean;
  playersOnline: number;
  playersMax: number;
  version: string;
  motd: string;
  latencyMs: number;
  favicon: string | null;
  error: string | null;
}

export interface ModHit {
  projectId: string;
  slug: string;
  title: string;
  description: string;
  iconUrl: string | null;
  downloads: number;
  author: string;
  categories: string[];
  versions: string[];
}

export interface SearchPage {
  hits: ModHit[];
  total: number;
  offset: number;
  limit: number;
}

export interface ModFile {
  url: string;
  filename: string;
  size: number;
  sha1: string | null;
}

export interface ModVersion {
  id: string;
  projectId: string;
  name: string;
  versionNumber: string;
  versionType: string;
  loaders: string[];
  gameVersions: string[];
  datePublished: string;
  file: ModFile | null;
  requiredProjects: string[];
  requiredVersions: string[];
}

export interface ScanFinding {
  code: string;
  title: string;
  detail: string;
  severity: "malicious" | "suspicious" | string;
}

export interface JarScanResult {
  fileName: string;
  modName: string | null;
  verdict: "clean" | "suspicious" | "malicious" | string;
  findings: ScanFinding[];
  removed: boolean;
  quarantinePath: string | null;
  sha256: string;
  error: string | null;
}

export interface QuarantinedJar {
  fileName: string;
  storedName: string;
  size: number;
  quarantinedAt: number;
}

export interface ScanReport {
  profileId: string;
  scanned: number;
  clean: number;
  suspicious: number;
  malicious: number;
  removed: number;
  results: JarScanResult[];
  summary: string;
}

export interface PreflightFix {
  kind: "install" | "remove" | "disable" | "update" | "redownload" | string;
  value: string;
  label: string;
}

export interface PreflightIssue {
  id: string;
  severity: "error" | "warning" | string;
  title: string;
  detail: string;
  modId: string | null;
  modName: string | null;
  fix: PreflightFix | null;
}

export interface PreflightReport {
  issues: PreflightIssue[];
  errors: number;
  warnings: number;
  summary: string;
}

export interface ProfileSnapshot {
  id: string;
  profileId: string;
  created: number;
  reason: string;
  mods: ProfileMod[];
}

export interface InstallProgress {
  profileId: string;
  stage: string;
  message: string;
  current: number;
  total: number;
  done: boolean;
  error: string | null;
}

export interface PresetDiffEntry {
  name: string;
  slug: string | null;
  status: "onlyA" | "onlyB" | string;
  description?: string | null;
}

export interface DeviceStart {
  userCode: string;
  verificationUri: string;
  deviceCode: string;
  interval: number;
  expiresIn: number;
  message: string;
}

export interface McpStatus {
  running: boolean;
  enabled: boolean;
  port: number;
  url: string;
  token: string;
  tools: number;
}

export interface GameStarted {
  profileId: string;
  pid: number;
  logFile: string;
}

export interface ModUpdate {
  modId: string;
  name: string;
  current: string | null;
  latest: string;
  versionId: string;
}

export interface InstanceEntry {
  name: string;
  size: number;
  modified: number;
  directory: boolean;
}

export interface CrashInfo {
  profileId: string;
  runId: string | null;
  name: string;
  code: number | null;
  reason: string;
  details: string[];
  logTail: string;
  logFile: string | null;
  crashReport: string | null;
}

export interface PreflightEvent {
  profileId: string;
  report: PreflightReport;
  blocking?: boolean;
}

export interface SessionInstance {
  runId: string;
  profileId: string;
  pid: number;
  name: string;
  loader: string;
  minecraft: string;
  started: number;
  ended: number | null;
  code: number | null;
  stopped: boolean;
  running: boolean;
  logFile: string | null;
}
