import { execFileSync, spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { javaMajorVersion } from "./engine";

export interface JavaInfo {
  path: string | null;
  version: number | null;
}

let cached: JavaInfo | null = null;

export function detectJava(): JavaInfo {
  if (cached) return cached;
  const executable = process.platform === "win32" ? "java.exe" : "java";
  const candidates: string[] = [];

  if (process.env.JAVA_HOME) {
    candidates.push(path.join(process.env.JAVA_HOME, "bin", executable));
  }
  try {
    const which = process.platform === "win32" ? "where" : "which";
    const found = execFileSync(which, ["java"], { encoding: "utf8" }).trim().split(/\r?\n/)[0];
    if (found) candidates.push(found);
  } catch {
    // java not on PATH
  }

  for (const candidate of candidates) {
    if (!fs.existsSync(candidate)) continue;
    const version = probe(candidate);
    if (version !== null) {
      cached = { path: candidate, version };
      return cached;
    }
  }
  cached = { path: null, version: null };
  return cached;
}

export function probe(javaPath: string): number | null {
  // `java -version` prints to stderr, so read both streams instead of relying
  // on an exception or stdout.
  const result = spawnSync(javaPath, ["-version"], { encoding: "utf8", timeout: 15000 });
  const output = `${result.stdout ?? ""}\n${result.stderr ?? ""}`;
  return javaMajorVersion(output);
}
