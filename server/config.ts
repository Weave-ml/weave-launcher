import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import type { Settings, SystemInfo } from "../shared/types";
import { detectJava } from "./java";

export const WORKSPACE_ROOT = process.cwd();
export const DATA_DIR = process.env.WEAVE_DATA ?? path.join(os.homedir(), ".weave");
export const INSTANCES_DIR = path.join(DATA_DIR, "instances");
export const DEFAULT_INSTANCE = path.join(INSTANCES_DIR, "main");
export const CACHE_DIR = path.join(DATA_DIR, "cache");
export const SETTINGS_FILE = path.join(DATA_DIR, "launcher.json");
export const BRANDING_CANDIDATES = [
  path.join(WORKSPACE_ROOT, "assets", "icon.png"),
  path.join(WORKSPACE_ROOT, "..", "assets", "icon.png"),
  path.join(WORKSPACE_ROOT, "public", "icon.png"),
];

export const WEAVE_VERSION = "0.1.0";
export const LAUNCHER_NAME = "weave-launcher";

export function maxMemoryMb(): number {
  return Math.min(8192, Math.max(1024, Math.floor(os.totalmem() / 1024 / 1024 / 2)));
}

export function defaultSettings(): Settings {
  return {
    memoryMb: Math.min(2048, maxMemoryMb()),
    javaPath: "",
    mcVersion: "1.21.1",
    neoForgeVersion: "21.1.268",
    downloadAssets: true,
    account: {
      name: "Player",
      uuid: "00000000000000000000000000000000",
      type: "offline",
    },
  };
}

export function loadSettings(): Settings {
  const defaults = defaultSettings();
  try {
    if (!fs.existsSync(SETTINGS_FILE)) return defaults;
    const parsed = JSON.parse(fs.readFileSync(SETTINGS_FILE, "utf8")) as Partial<Settings>;
    return {
      ...defaults,
      ...parsed,
      account: { ...defaults.account, ...(parsed.account ?? {}) },
      memoryMb: Math.min(maxMemoryMb(), Math.max(1024, parsed.memoryMb ?? defaults.memoryMb)),
    };
  } catch {
    return defaults;
  }
}

export function saveSettings(patch: Partial<Settings>): Settings {
  const current = loadSettings();
  const next: Settings = {
    ...current,
    ...patch,
    account: { ...current.account, ...(patch.account ?? {}) },
  };
  next.memoryMb = Math.min(maxMemoryMb(), Math.max(1024, Math.round(next.memoryMb)));
  fs.mkdirSync(DATA_DIR, { recursive: true });
  fs.writeFileSync(SETTINGS_FILE, JSON.stringify(next, null, 2));
  return next;
}

export function resolveJava(settings: Settings): string | null {
  if (settings.javaPath && fs.existsSync(settings.javaPath)) return settings.javaPath;
  const detected = detectJava();
  return detected.path;
}

export function systemInfo(settings: Settings): SystemInfo {
  const java = detectJava();
  const javaPath = settings.javaPath && fs.existsSync(settings.javaPath) ? settings.javaPath : java.path;
  const version = settings.javaPath && fs.existsSync(settings.javaPath) ? java.version : java.version;
  return {
    platform: `${os.type()} ${os.release()}`,
    arch: process.arch,
    cpus: os.cpus().length,
    totalMemoryMb: Math.floor(os.totalmem() / 1024 / 1024),
    freeMemoryMb: Math.floor(os.freemem() / 1024 / 1024),
    javaPath,
    javaVersion: version,
    javaOk: (version ?? 0) >= 21,
  };
}

export function iconPath(): string | null {
  for (const candidate of BRANDING_CANDIDATES) {
    if (fs.existsSync(candidate)) return candidate;
  }
  return null;
}
