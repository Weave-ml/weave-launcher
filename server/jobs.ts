import type { JobSnapshot } from "../shared/types";

const MAX_LOG_LINES = 2000;

export const job: JobSnapshot = {
  running: false,
  kind: null,
  step: "",
  progress: 0,
  log: [],
  error: null,
  exitCode: null,
};

export function begin(kind: "install" | "launch"): void {
  job.running = true;
  job.kind = kind;
  job.step = kind === "install" ? "Starting install" : "Starting Minecraft";
  job.progress = 0;
  job.log = [];
  job.error = null;
  job.exitCode = null;
  log(`=== Weave ${kind} ===`);
}

export function log(line: string): void {
  for (const split of line.split(/\r?\n/)) {
    if (split.length === 0) continue;
    job.log.push(split);
  }
  if (job.log.length > MAX_LOG_LINES) {
    job.log.splice(0, job.log.length - MAX_LOG_LINES);
  }
}

export function step(name: string, progress: number): void {
  job.step = name;
  job.progress = Math.max(job.progress, Math.min(100, Math.round(progress)));
  log(`→ ${name}`);
}

export function finish(message = "Done", exitCode = 0): void {
  job.running = false;
  job.step = message;
  job.progress = 100;
  job.exitCode = exitCode;
  log(`=== ${message} ===`);
}

export function fail(message: string): void {
  job.running = false;
  job.step = "Failed";
  job.error = message;
  log(`ERROR: ${message}`);
}
