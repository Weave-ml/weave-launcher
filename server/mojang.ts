import crypto from "node:crypto";
import fs from "node:fs";
import { createWriteStream } from "node:fs";
import path from "node:path";
import { Readable } from "node:stream";
import { pipeline } from "node:stream/promises";
import type { VersionJson } from "../shared/types";
import { parseVersionJson } from "./engine";

export const VERSION_MANIFEST = "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json";
export const USER_AGENT = "WeaveLauncher/0.1 (https://github.com/Weave-ml/weave-launcher)";

export interface VersionEntry {
  id: string;
  type: string;
  url: string;
  sha1?: string;
}

const jsonCache = new Map<string, unknown>();

export async function getJson<T>(url: string): Promise<T> {
  const cached = jsonCache.get(url);
  if (cached) return cached as T;
  const response = await fetch(url, { headers: { "User-Agent": USER_AGENT } });
  if (!response.ok) {
    throw new Error(`HTTP ${response.status} for ${url}`);
  }
  const value = (await response.json()) as T;
  jsonCache.set(url, value);
  return value;
}

export async function getVersions(): Promise<VersionEntry[]> {
  const manifest = await getJson<{ versions: VersionEntry[] }>(VERSION_MANIFEST);
  return manifest.versions;
}

export async function getVersion(id: string): Promise<VersionJson> {
  const versions = await getVersions();
  const entry = versions.find((version) => version.id === id);
  if (!entry) throw new Error(`Unknown Minecraft version: ${id}`);
  return parseVersionJson(await getJson<unknown>(entry.url));
}

export function sha1File(file: string): string {
  const hash = crypto.createHash("sha1");
  hash.update(fs.readFileSync(file));
  return hash.digest("hex");
}

export async function downloadFile(
  url: string,
  destination: string,
  sha1?: string,
): Promise<boolean> {
  if (fs.existsSync(destination)) {
    if (!sha1 || sha1File(destination) === sha1.toLowerCase()) {
      return false;
    }
    fs.rmSync(destination, { force: true });
  }
  fs.mkdirSync(path.dirname(destination), { recursive: true });
  const temporary = `${destination}.part`;
  const response = await fetch(url, { headers: { "User-Agent": USER_AGENT } });
  if (!response.ok || !response.body) {
    throw new Error(`HTTP ${response.status} for ${url}`);
  }
  await pipeline(Readable.fromWeb(response.body as never), createWriteStream(temporary));
  if (sha1 && sha1File(temporary) !== sha1.toLowerCase()) {
    fs.rmSync(temporary, { force: true });
    throw new Error(`SHA-1 mismatch for ${url}`);
  }
  fs.renameSync(temporary, destination);
  return true;
}

/** Run tasks with bounded concurrency so weak machines stay responsive. */
export async function mapLimit<T>(
  items: T[],
  limit: number,
  worker: (item: T, index: number) => Promise<void>,
): Promise<void> {
  let next = 0;
  const runners = Array.from({ length: Math.min(limit, items.length) }, async () => {
    while (true) {
      const index = next++;
      if (index >= items.length) return;
      await worker(items[index], index);
    }
  });
  await Promise.all(runners);
}
