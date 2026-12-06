import os from "node:os";
import path from "node:path";
import type {
  Argument,
  DownloadInfo,
  Library,
  RawArgument,
  Rule,
  RuleEnvironment,
  VersionJson,
} from "../shared/types";

/** Normalise Mojang's argument arrays into {rules, values}. */
export function normalizeArguments(raw: RawArgument[] | undefined): Argument[] {
  if (!raw) return [];
  return raw.map((entry) => {
    if (typeof entry === "string") {
      return { rules: [], values: [entry] };
    }
    const values = Array.isArray(entry.value) ? entry.value : [entry.value];
    return { rules: entry.rules ?? [], values };
  });
}

export function parseVersionJson(raw: unknown): VersionJson {
  const value = raw as Partial<VersionJson> & { arguments?: { jvm?: RawArgument[]; game?: RawArgument[] } };
  return {
    id: value.id ?? "",
    inheritsFrom: value.inheritsFrom,
    mainClass: value.mainClass ?? "",
    type: value.type,
    assets: value.assets,
    assetIndex: value.assetIndex,
    downloads: value.downloads,
    libraries: value.libraries ?? [],
    arguments: {
      jvm: normalizeArguments(value.arguments?.jvm),
      game: normalizeArguments(value.arguments?.game),
    },
    minecraftArguments: value.minecraftArguments,
    javaVersion: value.javaVersion,
  };
}

export function currentEnvironment(): RuleEnvironment {
  const platform = process.platform;
  const osName = platform === "win32" ? "windows" : platform === "darwin" ? "osx" : "linux";
  const arch = process.arch === "x64" ? "x64" : process.arch === "arm64" ? "arm64" : process.arch;
  return {
    osName,
    osArch: arch,
    osVersion: os.release(),
    features: {},
  };
}

export function rulesAllow(rules: Rule[] | undefined, env: RuleEnvironment): boolean {
  if (!rules || rules.length === 0) return true;
  let allowed = false;
  for (const rule of rules) {
    if (ruleMatches(rule, env)) {
      allowed = rule.action === "allow";
    }
  }
  return allowed;
}

function ruleMatches(rule: Rule, env: RuleEnvironment): boolean {
  if (rule.os) {
    if (rule.os.name && rule.os.name !== env.osName) return false;
    if (rule.os.arch && rule.os.arch !== env.osArch) return false;
    if (rule.os.version && !new RegExp(rule.os.version).test(env.osVersion)) return false;
  }
  if (rule.features) {
    for (const [key, expected] of Object.entries(rule.features)) {
      if ((env.features[key] ?? false) !== expected) return false;
    }
  }
  return true;
}

export function libraryClassifier(library: Library): string | undefined {
  const parts = library.name.split(":");
  return parts.length > 3 ? parts[3] : undefined;
}

export function libraryExtension(library: Library): string {
  const at = library.name.indexOf("@");
  return at >= 0 ? library.name.slice(at + 1) : "jar";
}

export function libraryPath(library: Library): string {
  if (library.downloads?.artifact?.path) {
    return library.downloads.artifact.path;
  }
  const [group, artifact, version] = library.name.split(":");
  const classifier = libraryClassifier(library);
  const fileName = `${artifact}-${version}${classifier ? `-${classifier}` : ""}.${libraryExtension(library)}`;
  return `${group.replaceAll(".", "/")}/${artifact}/${version}/${fileName}`;
}

export function defaultRepository(group: string): string {
  if (group.startsWith("net.neoforged") || group.startsWith("cpw.mods") || group.startsWith("net.minecraftforge")) {
    return "https://maven.neoforged.net/releases/";
  }
  if (group.startsWith("net.fabricmc")) {
    return "https://maven.fabricmc.net/";
  }
  return "https://libraries.minecraft.net/";
}

export function libraryUrl(library: Library): string | null {
  if (library.downloads?.artifact?.url) {
    return library.downloads.artifact.url;
  }
  const group = library.name.split(":")[0] ?? "";
  const base = library.url ?? defaultRepository(group);
  return `${base.endsWith("/") ? base : `${base}/`}${libraryPath(library)}`;
}

export function librarySha1(library: Library): string | undefined {
  return library.downloads?.artifact?.sha1;
}

export function isNative(library: Library): boolean {
  if (library.natives && Object.keys(library.natives).length > 0) return true;
  const classifier = libraryClassifier(library);
  return Boolean(classifier?.startsWith("natives-"));
}

export function nativeDownload(library: Library, env: RuleEnvironment): DownloadInfo | undefined {
  const classifier = library.natives?.[env.osName] ?? libraryClassifier(library);
  if (!classifier) return undefined;
  return library.downloads?.classifiers?.[classifier];
}

/** Merge a child profile over a parent, the way launchers resolve inheritsFrom. */
export function mergeVersions(parent: VersionJson, child: VersionJson): VersionJson {
  const jvm = [...(parent.arguments?.jvm ?? []), ...(child.arguments?.jvm ?? [])];
  const game = [...(parent.arguments?.game ?? []), ...(child.arguments?.game ?? [])];
  return {
    id: child.id || parent.id,
    inheritsFrom: child.inheritsFrom,
    mainClass: child.mainClass || parent.mainClass,
    type: child.type ?? parent.type,
    assets: child.assets ?? parent.assets,
    assetIndex: child.assetIndex ?? parent.assetIndex,
    downloads: { ...(parent.downloads ?? {}), ...(child.downloads ?? {}) },
    libraries: [...parent.libraries, ...child.libraries],
    arguments: { jvm, game },
    minecraftArguments: child.minecraftArguments ?? parent.minecraftArguments,
    javaVersion: child.javaVersion ?? parent.javaVersion,
  };
}

export function substitute(input: string, placeholders: Record<string, string>): string {
  let result = input;
  for (const [key, value] of Object.entries(placeholders)) {
    result = result.split(`\${${key}}`).join(value ?? "");
  }
  return result;
}

export interface BuildOptions {
  gameDirectory: string;
  assetsDirectory: string;
  libraryDirectory: string;
  nativesDirectory: string;
  versionName: string;
  playerName: string;
  playerUuid: string;
  accessToken: string;
  userType: string;
  launcherName: string;
  launcherVersion: string;
  extraJvmArgs: string[];
  extraGameArgs: string[];
  env?: RuleEnvironment;
}

export interface BuiltCommand {
  jvmArgs: string[];
  mainClass: string;
  gameArgs: string[];
  classpath: string[];
  nativeJars: string[];
}

export function buildCommand(version: VersionJson, options: BuildOptions): BuiltCommand {
  const env = options.env ?? currentEnvironment();
  const classpath: string[] = [];
  const nativeJars: string[] = [];

  for (const library of version.libraries) {
    if (!rulesAllow(library.rules, env)) continue;
    const file = path.join(options.libraryDirectory, libraryPath(library));
    if (isNative(library)) {
      nativeJars.push(file);
    } else {
      classpath.push(file);
    }
  }

  const placeholders: Record<string, string> = {
    auth_player_name: options.playerName,
    version_name: options.versionName,
    game_directory: options.gameDirectory,
    assets_root: options.assetsDirectory,
    assets_index_name: version.assets ?? "legacy",
    auth_uuid: options.playerUuid,
    auth_access_token: options.accessToken,
    user_type: options.userType,
    version_type: version.type ?? "release",
    natives_directory: options.nativesDirectory,
    launcher_name: options.launcherName,
    launcher_version: options.launcherVersion,
    library_directory: options.libraryDirectory,
    classpath_separator: path.delimiter,
    classpath: classpath.join(path.delimiter),
  };

  const flatten = (args: Argument[]) => {
    const out: string[] = [];
    for (const argument of args) {
      if (!rulesAllow(argument.rules, env)) continue;
      for (const value of argument.values) {
        out.push(substitute(value, placeholders));
      }
    }
    return out;
  };

  const jvmArgs = flatten(version.arguments?.jvm ?? []);
  const gameArgs = flatten(version.arguments?.game ?? []);

  if (version.minecraftArguments && gameArgs.length === 0) {
    for (const token of version.minecraftArguments.split(" ")) {
      gameArgs.push(substitute(token, placeholders));
    }
  }

  jvmArgs.push(...options.extraJvmArgs);
  gameArgs.push(...options.extraGameArgs);

  return {
    jvmArgs,
    mainClass: version.mainClass,
    gameArgs,
    classpath,
    nativeJars,
  };
}

export function javaMajorVersion(output: string): number | null {
  const match = /version "(\d+)(?:\.(\d+))?/.exec(output);
  if (!match) return null;
  const major = Number.parseInt(match[1], 10);
  return major === 1 && match[2] ? Number.parseInt(match[2], 10) : major;
}

export function latestFor(versions: string[], minecraftVersion: string): string | null {
  const series = seriesFor(minecraftVersion);
  let newest: string | null = null;
  for (const version of versions) {
    if (version.startsWith(`${series}.`)) newest = version;
  }
  return newest;
}

export function seriesFor(minecraftVersion: string): string {
  const parts = minecraftVersion.split(".");
  if (parts.length >= 3 && parts[0] === "1") {
    return `${parts[1]}.${parts[2]}`;
  }
  return parts.length >= 2 ? `${parts[0]}.${parts[1]}` : minecraftVersion;
}
