import { spawn } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import type { Settings } from "../shared/types";
import { instanceDirectory, isInstalled, profilePath } from "./install";
import { buildCommand, currentEnvironment, parseVersionJson } from "./engine";
import { begin, finish, job, log } from "./jobs";
import { resolveJava } from "./config";

export function launchInstance(settings: Settings): { pid: number | undefined } {
  const java = resolveJava(settings);
  if (!java) {
    throw new Error("No Java 21 runtime found. Set the Java path in Settings.");
  }
  const instance = instanceDirectory();
  if (!isInstalled(instance)) {
    throw new Error("The instance is not installed yet. Install it first.");
  }
  const version = parseVersionJson(JSON.parse(fs.readFileSync(profilePath(instance), "utf8")));
  const natives = path.join(instance, "natives");
  fs.mkdirSync(natives, { recursive: true });

  const built = buildCommand(version, {
    gameDirectory: instance,
    assetsDirectory: path.join(instance, "assets"),
    libraryDirectory: path.join(instance, "libraries"),
    nativesDirectory: natives,
    versionName: settings.mcVersion,
    playerName: settings.account.name,
    playerUuid: settings.account.uuid,
    accessToken: settings.account.type === "offline" ? "0" : "0",
    userType: settings.account.type === "offline" ? "legacy" : "msa",
    launcherName: "weave-launcher",
    launcherVersion: "0.1.0",
    extraJvmArgs: [`-Xmx${settings.memoryMb}M`, "-Xms512M", "-Dweave.launcher=weave-launcher"],
    extraGameArgs: [],
    env: currentEnvironment(),
  });

  const args = [...built.jvmArgs, built.mainClass, ...built.gameArgs];
  begin("launch");
  log(`Java: ${java}`);
  log(`Memory: ${settings.memoryMb} MB`);
  log(`Account: ${settings.account.name} (${settings.account.type})`);
  log(`${built.classpath.length} classpath entries, ${built.nativeJars.length} native jars`);

  const child = spawn(java, args, {
    cwd: instance,
    stdio: ["ignore", "pipe", "pipe"],
  });
  child.stdout.on("data", (data: Buffer) => log(data.toString()));
  child.stderr.on("data", (data: Buffer) => log(data.toString()));
  child.on("error", (error) => {
    job.error = error.message;
    finish("Could not start Minecraft", 1);
  });
  child.on("close", (code) => {
    finish(code === 0 ? "Minecraft closed" : `Minecraft exited with code ${code}`, code ?? 1);
  });

  return { pid: child.pid };
}
