import { spawn } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { downloadFile, getJson, mapLimit, USER_AGENT } from "./mojang";
import { latestFor, seriesFor } from "./engine";

export const NEOFORGE_MAVEN = "https://maven.neoforged.net/releases/net/neoforged/neoforge/";

export async function neoForgeVersions(): Promise<string[]> {
  const xml = await (await fetch(`${NEOFORGE_MAVEN}maven-metadata.xml`, {
    headers: { "User-Agent": USER_AGENT },
  })).text();
  const versions: string[] = [];
  for (const match of xml.matchAll(/<version>([^<]+)<\/version>/g)) {
    const value = match[1].trim();
    if (/^\d+\.\d+\.\d+$/.test(value)) versions.push(value);
  }
  return versions;
}

export function resolveNeoForge(versions: string[], mcVersion: string, requested: string): string {
  if (requested && requested !== "latest") {
    if (!requested.startsWith(`${seriesFor(mcVersion)}.`)) {
      throw new Error(`NeoForge ${requested} is not built for Minecraft ${mcVersion}`);
    }
    return requested;
  }
  const latest = latestFor(versions, mcVersion);
  if (!latest) throw new Error(`No NeoForge build found for Minecraft ${mcVersion}`);
  return latest;
}

export async function downloadInstaller(
  version: string,
  cacheDir: string,
  onLog: (line: string) => void,
): Promise<string> {
  const target = path.join(cacheDir, `neoforge-${version}-installer.jar`);
  const url = `${NEOFORGE_MAVEN}${version}/neoforge-${version}-installer.jar`;
  onLog(`Downloading ${url}`);
  await downloadFile(url, target);
  return target;
}

export function writeLauncherProfiles(instance: string): void {
  fs.mkdirSync(instance, { recursive: true });
  const file = path.join(instance, "launcher_profiles.json");
  if (fs.existsSync(file)) return;
  fs.writeFileSync(
    file,
    JSON.stringify({ profiles: {}, settings: { enableSnapshots: false }, version: 3 }, null, 2),
  );
}

export function runInstaller(
  javaPath: string,
  installer: string,
  instance: string,
  cacheDir: string,
  onLog: (line: string) => void,
): Promise<number> {
  return new Promise((resolve, reject) => {
    const child = spawn(
      javaPath,
      ["-Xmx1G", "-Djava.awt.headless=true", "-jar", installer, "--install-client", instance],
      { cwd: cacheDir, stdio: ["ignore", "pipe", "pipe"] },
    );
    let settled = false;
    const handle = (data: Buffer) => {
      for (const line of data.toString().split(/\r?\n/)) {
        if (line.trim()) onLog(line);
      }
    };
    child.stdout.on("data", handle);
    child.stderr.on("data", handle);
    child.on("error", (error) => {
      if (!settled) {
        settled = true;
        reject(error);
      }
    });
    child.on("close", (code) => {
      if (!settled) {
        settled = true;
        resolve(code ?? 1);
      }
    });
  });
}

export function installedProfilePath(instance: string, version: string): string | null {
  const file = path.join(instance, "versions", `neoforge-${version}`, `neoforge-${version}.json`);
  return fs.existsSync(file) ? file : null;
}

export async function parallelDownloads(
  files: { url: string; destination: string; sha1?: string }[],
  onProgress: (done: number, total: number) => void,
  concurrency = 4,
): Promise<{ done: number; failed: string[] }> {
  let done = 0;
  const failed: string[] = [];
  await mapLimit(files, concurrency, async (file) => {
    try {
      await downloadFile(file.url, file.destination, file.sha1);
    } catch (error) {
      failed.push(`${path.basename(file.destination)}: ${(error as Error).message}`);
    }
    done++;
    if (done % 10 === 0 || done === files.length) onProgress(done, files.length);
  });
  return { done, failed };
}

export { getJson };
