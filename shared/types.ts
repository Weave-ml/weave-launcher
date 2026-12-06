export interface Rule {
  action: "allow" | "disallow";
  os?: { name?: string; arch?: string; version?: string };
  features?: Record<string, boolean>;
}

export type RawArgument = string | { rules?: Rule[]; value: string | string[] };

export interface Argument {
  rules: Rule[];
  values: string[];
}

export interface DownloadInfo {
  path?: string;
  url?: string;
  sha1?: string;
  size?: number;
}

export interface Library {
  name: string;
  url?: string;
  downloads?: {
    artifact?: DownloadInfo;
    classifiers?: Record<string, DownloadInfo>;
  };
  natives?: Record<string, string>;
  rules?: Rule[];
}

export interface AssetIndex {
  id: string;
  url: string;
  sha1?: string;
  size?: number;
  totalSize?: number;
}

export interface VersionJson {
  id: string;
  inheritsFrom?: string;
  mainClass: string;
  type?: string;
  assets?: string;
  assetIndex?: AssetIndex;
  downloads?: Record<string, DownloadInfo>;
  libraries: Library[];
  arguments?: { jvm?: Argument[]; game?: Argument[] };
  minecraftArguments?: string;
  javaVersion?: { component?: string; majorVersion?: number };
}

export interface RuleEnvironment {
  osName: "windows" | "linux" | "osx";
  osArch: string;
  osVersion: string;
  features: Record<string, boolean>;
}

export interface Settings {
  memoryMb: number;
  javaPath: string;
  mcVersion: string;
  neoForgeVersion: string;
  downloadAssets: boolean;
  account: { name: string; uuid: string; type: "offline" | "microsoft" };
}

export interface SystemInfo {
  platform: string;
  arch: string;
  cpus: number;
  totalMemoryMb: number;
  freeMemoryMb: number;
  javaPath: string | null;
  javaVersion: number | null;
  javaOk: boolean;
}

export interface JobSnapshot {
  running: boolean;
  kind: "install" | "launch" | null;
  step: string;
  progress: number;
  log: string[];
  error: string | null;
  exitCode: number | null;
}

export interface InstalledMod {
  file: string;
  id: string;
  version: string;
  name: string;
  ecosystem: "Fabric" | "NeoForge" | "Weave" | "Unknown";
  environment: string;
  enabled: boolean;
  requiresFabricApi: boolean;
  problems: string[];
}

export interface ModScan {
  directory: string;
  mods: InstalledMod[];
  issues: { severity: "error" | "warning" | "info"; message: string }[];
}

export interface InstanceState {
  directory: string;
  installed: boolean;
  profileMainClass: string | null;
  minecraftVersion: string | null;
  neoForgeVersion: string | null;
  modsCount: number;
}

export interface LauncherState {
  system: SystemInfo;
  settings: Settings;
  instance: InstanceState;
  job: JobSnapshot;
  branding: { icon: boolean };
}
