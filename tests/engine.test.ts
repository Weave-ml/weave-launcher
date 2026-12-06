import { describe, expect, it } from "vitest";
import {
  buildCommand,
  javaMajorVersion,
  libraryPath,
  libraryUrl,
  mergeVersions,
  parseVersionJson,
  rulesAllow,
  seriesFor,
  substitute,
} from "../server/engine";
import type { RuleEnvironment } from "../shared/types";

const linux: RuleEnvironment = { osName: "linux", osArch: "x64", osVersion: "6.8", features: {} };
const windows: RuleEnvironment = { osName: "windows", osArch: "x64", osVersion: "10.0", features: {} };

const vanilla = parseVersionJson({
  id: "1.21.1",
  mainClass: "net.minecraft.client.main.Main",
  type: "release",
  assets: "17",
  libraries: [
    {
      name: "com.example:plain:1.0",
      downloads: {
        artifact: { path: "com/example/plain/1.0/plain-1.0.jar", url: "https://example.invalid/plain.jar", sha1: "aa" },
      },
    },
    {
      name: "org.lwjgl:lwjgl:3.3.3:natives-linux",
      downloads: {
        artifact: {
          path: "org/lwjgl/lwjgl/3.3.3/lwjgl-3.3.3-natives-linux.jar",
          url: "https://example.invalid/natives.jar",
          sha1: "bb",
        },
      },
    },
    {
      name: "com.example:windows-only:1.0",
      rules: [{ action: "allow", os: { name: "windows" } }],
    },
  ],
  arguments: {
    jvm: ["-Djava.library.path=${natives_directory}", "-cp", "${classpath}"],
    game: [
      "--username",
      "${auth_player_name}",
      { rules: [{ action: "allow", os: { name: "windows" } }], value: ["--win-only"] },
    ],
  },
});

const options = {
  gameDirectory: "/tmp/instance",
  assetsDirectory: "/tmp/instance/assets",
  libraryDirectory: "/tmp/instance/libraries",
  nativesDirectory: "/tmp/instance/natives",
  versionName: "1.21.1",
  playerName: "Steve",
  playerUuid: "uuid",
  accessToken: "0",
  userType: "legacy",
  launcherName: "weave-launcher",
  launcherVersion: "0.1.0",
  extraJvmArgs: ["-Xmx2G"],
  extraGameArgs: [],
};

describe("rules", () => {
  it("allows entries with no rules", () => {
    expect(rulesAllow(undefined, linux)).toBe(true);
  });

  it("applies the last matching rule", () => {
    expect(rulesAllow([{ action: "allow", os: { name: "windows" } }], linux)).toBe(false);
    expect(rulesAllow([{ action: "allow", os: { name: "linux" } }], linux)).toBe(true);
  });

  it("matches feature rules", () => {
    const env = { ...linux, features: { has_custom_resolution: true } };
    expect(rulesAllow([{ action: "allow", features: { has_custom_resolution: true } }], env)).toBe(true);
    expect(rulesAllow([{ action: "allow", features: { has_custom_resolution: true } }], linux)).toBe(false);
  });
});

describe("command building", () => {
  it("separates natives from the classpath and substitutes placeholders", () => {
    const command = buildCommand(vanilla, { ...options, env: linux });
    expect(command.mainClass).toBe("net.minecraft.client.main.Main");
    expect(command.classpath).toHaveLength(1);
    expect(command.classpath[0].endsWith("plain-1.0.jar")).toBe(true);
    expect(command.nativeJars).toHaveLength(1);
    expect(command.jvmArgs.some((arg) => arg.includes("${"))).toBe(false);
    expect(command.jvmArgs).toContain("-Xmx2G");
    expect(command.gameArgs).toContain("Steve");
    expect(command.gameArgs).not.toContain("--win-only");
  });

  it("includes windows-only arguments on windows", () => {
    const command = buildCommand(vanilla, { ...options, env: windows });
    expect(command.gameArgs).toContain("--win-only");
    expect(command.classpath).toHaveLength(2);
  });

  it("substitutes without leaving braces", () => {
    expect(substitute("${a}-${b}", { a: "x", b: "y" })).toBe("x-y");
  });
});

describe("profile merging", () => {
  it("lets the child override mainClass and append arguments", () => {
    const child = parseVersionJson({
      id: "neoforge-21.1.268",
      mainClass: "cpw.mods.bootstraplauncher.BootstrapLauncher",
      libraries: [{ name: "net.neoforged:neoforge:21.1.268" }],
      arguments: { jvm: ["-p", "modules"], game: ["--launchTarget", "forgeclient"] },
    });
    const merged = mergeVersions(vanilla, child);
    expect(merged.mainClass).toBe("cpw.mods.bootstraplauncher.BootstrapLauncher");
    expect(merged.libraries).toHaveLength(4);
    const jvm = merged.arguments?.jvm?.flatMap((argument) => argument.values) ?? [];
    const game = merged.arguments?.game?.flatMap((argument) => argument.values) ?? [];
    expect(jvm).toContain("modules");
    expect(jvm).toContain("${classpath}");
    expect(game).toContain("forgeclient");
  });
});

describe("library coordinates", () => {
  it("derives maven paths and repository URLs", () => {
    const library = parseVersionJson({
      id: "x",
      mainClass: "x",
      libraries: [{ name: "net.neoforged:neoforge:21.1.268" }],
    }).libraries[0];
    expect(libraryPath(library)).toBe("net/neoforged/neoforge/21.1.268/neoforge-21.1.268.jar");
    expect(libraryUrl(library)).toBe(
      "https://maven.neoforged.net/releases/net/neoforged/neoforge/21.1.268/neoforge-21.1.268.jar",
    );
  });

  it("keeps explicit repository URLs", () => {
    const library = parseVersionJson({
      id: "x",
      mainClass: "x",
      libraries: [{ name: "net.fabricmc:fabric-loader:0.16.14", url: "https://maven.fabricmc.net/" }],
    }).libraries[0];
    expect(libraryUrl(library)).toBe(
      "https://maven.fabricmc.net/net/fabricmc/fabric-loader/0.16.14/fabric-loader-0.16.14.jar",
    );
  });
});

describe("versions", () => {
  it("maps a Minecraft version to a NeoForge series", () => {
    expect(seriesFor("1.21.1")).toBe("21.1");
    expect(seriesFor("1.20.1")).toBe("20.1");
    expect(seriesFor("26.1.2")).toBe("26.1");
  });

  it("parses java -version output", () => {
    expect(javaMajorVersion('openjdk version "21.0.13" 2025-10-21')).toBe(21);
    expect(javaMajorVersion('java version "1.8.0_392"')).toBe(8);
    expect(javaMajorVersion("nonsense")).toBeNull();
  });
});
