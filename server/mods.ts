import AdmZip from "adm-zip";
import fs from "node:fs";
import path from "node:path";
import type { InstalledMod, ModScan } from "../shared/types";
import { instanceDirectory } from "./install";

const PLATFORM_IDS = new Set([
  "minecraft",
  "java",
  "neoforge",
  "forge",
  "fabricloader",
  "fabric-loader",
  "weave",
]);

interface Parsed {
  id: string;
  version: string;
  name: string;
  ecosystem: InstalledMod["ecosystem"];
  environment: string;
  required: string[];
}

function tomlValue(block: string, key: string): string | undefined {
  const match = new RegExp(`^\\s*${key}\\s*=\\s*"([^"]*)"`, "m").exec(block);
  return match?.[1];
}

function parseNeoForge(text: string): Parsed | null {
  const index = text.indexOf("[[mods]]");
  if (index < 0) return null;
  const rest = text.slice(index + "[[mods]]".length);
  const nextSection = rest.indexOf("[[");
  const block = nextSection >= 0 ? rest.slice(0, nextSection) : rest;
  const id = tomlValue(block, "modId");
  if (!id) return null;

  const required: string[] = [];
  const chunks = text.split(/\[\[dependencies\.[^\]]+\]\]/).slice(1);
  for (const chunk of chunks) {
    const depBlock = chunk.split("[[")[0];
    const target = tomlValue(depBlock, "modId");
    const type = tomlValue(depBlock, "type") ?? "required";
    if (target && type.toLowerCase() === "required") required.push(target);
  }

  return {
    id,
    version: tomlValue(block, "version") ?? "0.0.0",
    name: tomlValue(block, "displayName") ?? id,
    ecosystem: "NeoForge",
    environment: "*",
    required,
  };
}

function parseFabricLike(text: string, ecosystem: InstalledMod["ecosystem"]): Parsed | null {
  try {
    const json = JSON.parse(text) as {
      id?: string;
      version?: string;
      name?: string;
      environment?: string;
      depends?: Record<string, string>;
    };
    if (!json.id) return null;
    return {
      id: json.id,
      version: json.version ?? "0.0.0",
      name: json.name ?? json.id,
      ecosystem,
      environment: json.environment ?? "*",
      required: Object.keys(json.depends ?? {}),
    };
  } catch {
    return null;
  }
}

function readMod(file: string): Parsed | null {
  try {
    const zip = new AdmZip(file);
    const weave = zip.getEntry("weave.mod.json");
    if (weave) return parseFabricLike(zip.readAsText(weave), "Weave");
    const fabric = zip.getEntry("fabric.mod.json");
    if (fabric) return parseFabricLike(zip.readAsText(fabric), "Fabric");
    const neo = zip.getEntry("META-INF/neoforge.mods.toml") ?? zip.getEntry("META-INF/mods.toml");
    if (neo) return parseNeoForge(zip.readAsText(neo));
    return null;
  } catch {
    return null;
  }
}

export function scanMods(directory = path.join(instanceDirectory(), "mods")): ModScan {
  const mods: InstalledMod[] = [];
  const issues: ModScan["issues"] = [];
  if (!fs.existsSync(directory)) {
    return { directory, mods, issues };
  }

  for (const file of fs.readdirSync(directory).sort()) {
    const enabled = file.endsWith(".jar");
    if (!enabled && !file.endsWith(".jar.disabled")) continue;
    const parsed = readMod(path.join(directory, file));
    if (!parsed) {
      issues.push({ severity: "warning", message: `${file} has no Fabric, NeoForge or Weave manifest` });
      continue;
    }
    mods.push({
      file,
      id: parsed.id,
      version: parsed.version,
      name: parsed.name,
      ecosystem: parsed.ecosystem,
      environment: parsed.environment,
      enabled,
      requiresFabricApi: parsed.required.includes("fabric-api"),
      problems: [],
    });
  }

  const byId = new Map<string, InstalledMod[]>();
  for (const mod of mods.filter((entry) => entry.enabled)) {
    const key = mod.id.toLowerCase();
    byId.set(key, [...(byId.get(key) ?? []), mod]);
  }
  for (const [id, entries] of byId) {
    if (entries.length > 1) {
      const message = `Mod id "${id}" is provided by ${entries.map((entry) => entry.file).join(", ")}`;
      issues.push({ severity: "error", message });
      for (const entry of entries) entry.problems.push("Duplicate mod id");
    }
  }

  const present = new Set(byId.keys());
  for (const mod of mods.filter((entry) => entry.enabled)) {
    const parsed = byId.get(mod.id.toLowerCase())?.[0];
    if (parsed !== mod) continue;
    if (mod.ecosystem === "Fabric" && !present.has("fabric-api")) {
      if (mod.requiresFabricApi) {
        issues.push({
          severity: "error",
          message: `${mod.name} requires Fabric API, which is not installed`,
        });
        mod.problems.push("Missing Fabric API");
      }
    }
    if (mod.requiresFabricApi && !present.has("fabric-api")) {
      mod.problems.push("Missing Fabric API");
    }
  }

  const fabricCount = mods.filter((mod) => mod.enabled && mod.ecosystem === "Fabric").length;
  if (fabricCount > 0) {
    issues.push({
      severity: "warning",
      message:
        `${fabricCount} Fabric mod${fabricCount === 1 ? "" : "s"} found. Weave's Fabric runtime is not available yet ` +
        "(milestone M2), so these jars will not load in this build.",
    });
  }

  return { directory, mods, issues };
}

export function toggleMod(file: string, directory = path.join(instanceDirectory(), "mods")): string {
  const from = path.join(directory, file);
  if (!fs.existsSync(from)) throw new Error(`No such mod file: ${file}`);
  const target = file.endsWith(".disabled")
    ? path.join(directory, file.slice(0, -".disabled".length))
    : `${from}.disabled`;
  fs.renameSync(from, target);
  return path.basename(target);
}

export { PLATFORM_IDS };
