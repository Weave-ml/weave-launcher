import type { JobSnapshot, LauncherState, ModScan, Settings } from "../shared/types";

async function request<T>(path: string, init?: RequestInit): Promise<T> {
  const response = await fetch(path, {
    headers: { "Content-Type": "application/json" },
    ...init,
  });
  if (!response.ok) {
    const body = (await response.json().catch(() => ({}))) as { error?: string };
    throw new Error(body.error ?? `Request failed: ${response.status}`);
  }
  return (await response.json()) as T;
}

export const api = {
  state: () => request<LauncherState>("/api/state"),
  job: () => request<{ job: JobSnapshot; next: number }>("/api/job"),
  install: (body: { mcVersion: string; neoForgeVersion: string; downloadAssets: boolean }) =>
    request<{ started: boolean }>("/api/install", { method: "POST", body: JSON.stringify(body) }),
  launch: () => request<{ pid?: number }>("/api/launch", { method: "POST" }),
  mods: () => request<ModScan>("/api/mods"),
  toggleMod: (file: string) =>
    request<{ file: string }>("/api/mods/toggle", { method: "POST", body: JSON.stringify({ file }) }),
  saveSettings: (patch: Partial<Settings>) =>
    request<Settings>("/api/settings", { method: "POST", body: JSON.stringify(patch) }),
};
