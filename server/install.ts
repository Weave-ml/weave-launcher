import AdmZip from "adm-zip";
import fs from "node:fs";
import path from "node:path";
import type { Library, Settings, VersionJson } from "../shared/types";
import { CACHE_DIR, DEFAULT_INSTANCE } from "./config";
import {
  buildCommand,
  currentEnvironment,
  isNative,
  libraryPath,
  librarySha1,
  libraryUrl,
  mergeVersions,
  nativeDownload,
  parseVersionJson,
  rulesAllow,
} from "./engine";
import { job, log as jobLog, step } from "./jobs";
import { downloadFile, getJson, getVersion } from "./mojang";
import {
  downloadInstaller,
  installedProfilePath,
  neoForgeVersions,
  parallelDownloads,
  resolveNeoForge,
  runInstaller,
  writeLauncherProfiles,
} from "./neoforge";

export interface InstallOutcome {
  instance: string;
  minecraft: string;
  neoForge: string;
  mainClass: string;
  libraries: number;
  downloaded: number;
}

export function instanceDirectory(): string {
  return process.env.WEAVE_INSTANCE ?? DEFAULT_INSTANCE;
}

export function profilePath(instance = instanceDirectory()): string {
  return path.join(instance, "weave", "version.json");
}

export function isInstalled(instance = instanceDirectory()): boolean {
  return fs.existsSync(profilePath(instance));
}

export interface InstanceSummary {
  directory: string;
  installed: boolean;
  profileMainClass: string | null;
  minecraftVersion: string | null;
  neoForgeVersion: string | null;
  modsCount: number;
}

export function summarizeInstance(): InstanceSummary {
  const instance = instanceDirectory();
  const installed = isInstalled(instance);
  let mainClass: string | null = null;
  let minecraft: string | null = null;
  let neoForge: string | null = null;
  if (installed) {
    try {
      const profile = JSON.parse(fs.readFileSync(profilePath(instance), "utf8")) as VersionJson;
      mainClass = profile.mainClass ?? null;
    } catch {
      // corrupt profile is reported by the install state below
    }
  }
  const metaFile = path.join(instance, "weave", "instance.json");
  if (fs.existsSync(metaFile)) {
    try {
      const meta = JSON.parse(fs.readFileSync(metaFile, "utf8")) as {
        minecraft?: string;
        neoForge?: string;
      };
      minecraft = meta.minecraft ?? null;
      neoForge = meta.neoForge ?? null;
    } catch {
      // ignore
    }
  }
  const modsDir = path.join(instance, "mods");
  const modsCount = fs.existsSync(modsDir)
    ? fs.readdirSync(modsDir).filter((file) => file.endsWith(".jar")).length
    : 0;
  return {
    directory: instance,
    installed: installed && mainClass !== null,
    profileMainClass: mainClass,
    minecraftVersion: minecraft,
    neoForgeVersion: neoForge,
    modsCount,
  };
}

export async function installInstance(settings: Settings, javaPath: string): Promise<InstallOutcome> {
  const instance = instanceDirectory();
  fs.mkdirSync(instance, { recursive: true });
  fs.mkdirSync(CACHE_DIR, { recursive: true });

  step("Reading Minecraft manifest", 3);
  const minecraft = await getVersion(settings.mcVersion);
  jobLog(`Minecraft ${minecraft.id}, Java ${minecraft.javaVersion?.majorVersion ?? "?"}`);

  step("Resolving NeoForge", 6);
  const versions = await neoForgeVersions();
  const neoForge = resolveNeoForge(versions, settings.mcVersion, settings.neoForgeVersion);
  jobLog(`NeoForge ${neoForge}`);

  step("Downloading the NeoForge installer", 10);
  const installer = await downloadInstaller(neoForge, CACHE_DIR, jobLog);

  step("Installing NeoForge (official installer)", 25);
  writeLauncherProfiles(instance);
  const exitCode = await runInstaller(javaPath, installer, instance, CACHE_DIR, jobLog);
  if (exitCode !== 0) {
    throw new Error(`NeoForge installer exited with code ${exitCode}`);
  }

  step("Merging launch profiles", 45);
  const profileFile = installedProfilePath(instance, neoForge);
  if (!profileFile) throw new Error("NeoForge did not write a version profile");
  const neoProfile = parseVersionJson(JSON.parse(fs.readFileSync(profileFile, "utf8")));
  const merged = mergeVersions(minecraft, neoProfile);
  const env = currentEnvironment();

  const librariesDir = path.join(instance, "libraries");
  const nativesDir = path.join(instance, "natives");
  const assetsDir = path.join(instance, "assets");
  fs.mkdirSync(librariesDir, { recursive: true });
  fs.mkdirSync(nativesDir, { recursive: true });

  const libraries = merged.libraries.filter((library) => rulesAllow(library.rules, env));
  jobLog(`${libraries.length} libraries for this platform`);

  step("Downloading libraries", 50);
  let downloaded = 0;
  const files: { url: string; destination: string; sha1?: string }[] = [];
  for (const library of libraries) {
    const destination = path.join(librariesDir, libraryPath(library));
    if (isNative(library)) {
      const native = nativeDownload(library, env);
      if (native?.url) {
        files.push({ url: native.url, destination, sha1: native.sha1 });
      } else {
        const url = libraryUrl(library);
        if (url) files.push({ url, destination, sha1: librarySha1(library) });
      }
    } else {
      const url = libraryUrl(library);
      if (url) files.push({ url, destination, sha1: librarySha1(library) });
    }
  }
  const result = await parallelDownloads(files, (done, total) => {
    downloaded = done;
    step(`Downloading libraries ${done}/${total}`, 50 + (done / Math.max(1, total)) * 25);
  }, 4);
  if (result.failed.length > 0) {
    for (const failure of result.failed.slice(0, 10)) jobLog(`  ! ${failure}`);
    throw new Error(`${result.failed.length} libraries failed to download`);
  }

  step("Downloading the client jar", 78);
  const client = minecraft.downloads?.client;
  if (client?.url) {
    await downloadFile(
      client.url,
      path.join(instance, "versions", minecraft.id, `${minecraft.id}.jar`),
      client.sha1,
    );
  } else {
    throw new Error("The Minecraft version has no client download");
  }

  step("Extracting natives", 82);
  extractNatives(libraries, librariesDir, nativesDir, env);

  if (settings.downloadAssets && merged.assetIndex?.url) {
    step("Downloading assets", 85);
    await downloadAssets(merged, assetsDir, jobLog);
  } else {
    jobLog("Skipping assets (disabled in settings)");
  }

  step("Writing the Weave profile", 96);
  const built = buildCommand(merged, {
    gameDirectory: instance,
    assetsDirectory: assetsDir,
    libraryDirectory: librariesDir,
    nativesDirectory: nativesDir,
    versionName: settings.mcVersion,
    playerName: settings.account.name,
    playerUuid: settings.account.uuid,
    accessToken: "0",
    userType: "legacy",
    launcherName: "weave-launcher",
    launcherVersion: "0.1.0",
    extraJvmArgs: [],
    extraGameArgs: [],
    env,
  });
  jobLog(`mainClass ${built.mainClass}, ${built.classpath.length} classpath entries`);

  fs.mkdirSync(path.join(instance, "weave"), { recursive: true });
  fs.writeFileSync(profilePath(instance), JSON.stringify(merged, null, 2));
  fs.writeFileSync(
    path.join(instance, "weave", "instance.json"),
    JSON.stringify(
      {
        spec: 1,
        minecraft: settings.mcVersion,
        neoForge,
        weave: "0.1.0",
        mainClass: merged.mainClass,
        installedAt: new Date().toISOString(),
      },
      null,
      2,
    ),
  );

  return {
    instance,
    minecraft: settings.mcVersion,
    neoForge,
    mainClass: merged.mainClass,
    libraries: merged.libraries.length,
    downloaded: result.done,
  };
}

function extractNatives(
  libraries: Library[],
  librariesDir: string,
  nativesDir: string,
  env: ReturnType<typeof currentEnvironment>,
): void {
  for (const library of libraries) {
    if (!isNative(library)) continue;
    const file = path.join(librariesDir, libraryPath(library));
    if (!fs.existsSync(file)) continue;
    const zip = new AdmZip(file);
    for (const entry of zip.getEntries()) {
      if (entry.isDirectory) continue;
      if (entry.entryName.startsWith("META-INF/")) continue;
      if (entry.entryName.endsWith("module-info.class")) continue;
      const target = path.join(nativesDir, entry.entryName);
      fs.mkdirSync(path.dirname(target), { recursive: true });
      fs.writeFileSync(target, entry.getData());
    }
  }
  void env;
}

async function downloadAssets(
  version: VersionJson,
  assetsDir: string,
  onLog: (line: string) => void,
): Promise<void> {
  if (!version.assetIndex?.url) return;
  const index = await getJson<{ objects: Record<string, { hash: string; size: number }> }>(
    version.assetIndex.url,
  );
  const entries = Object.values(index.objects);
  onLog(`${entries.length} asset objects`);
  let done = 0;
  let failed = 0;
  for (let start = 0; start < entries.length; start += 200) {
    const batch = entries.slice(start, start + 200);
    await parallelDownloads(
      batch.map((entry) => ({
        url: `https://resources.download.minecraft.net/${entry.hash.slice(0, 2)}/${entry.hash}`,
        destination: path.join(assetsDir, "objects", entry.hash.slice(0, 2), entry.hash),
        sha1: entry.hash,
      })),
      () => undefined,
      8,
    ).then((result) => {
      done += batch.length - result.failed.length;
      failed += result.failed.length;
    });
    const progress = 85 + (done / Math.max(1, entries.length)) * 10;
    step(`Downloading assets ${done}/${entries.length}`, progress);
  }
  if (failed > 0) onLog(`  ! ${failed} assets failed; the game may miss sounds or languages`);
}
