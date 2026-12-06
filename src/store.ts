import { create } from "zustand";
import { api } from "./api";
import { applyAccent, DEFAULT_ACCENT } from "./lib/accent";
import type {
  Account,
  InstallProgress,
  Preset,
  Profile,
  Server,
  ServerStatus,
  Session,
  Settings,
} from "./types";

export interface Toast {
  id: number;
  message: string;
  kind: "info" | "error" | "success";
}

interface LauncherState {
  ready: boolean;
  fatal: string | null;
  profiles: Profile[];
  presets: Preset[];
  accounts: Account[];
  servers: Server[];
  sessions: Session[];
  settings: Settings;
  activeProfile: string | null;
  activeAccount: string | null;
  dataDir: string;
  progress: Record<string, InstallProgress>;
  statuses: Record<string, ServerStatus>;
  toasts: Toast[];
  /// PNG dropped on the window, waiting for the skins page to preview it
  pendingSkin: string | null;
  setPendingSkin: (path: string | null) => void;
  /// profiles that exited non-zero in this session, by exit code
  crashedProfiles: Record<string, number | null>;
  markCrashed: (profileId: string, code: number | null) => void;
  clearCrashed: (profileId: string) => void;
  refresh: () => Promise<void>;
  setProgress: (value: InstallProgress) => void;
  setStatuses: (values: ServerStatus[]) => void;
  toast: (message: string, kind?: Toast["kind"]) => void;
  dismissToast: (id: number) => void;
}

let toastId = 0;

export const useLauncher = create<LauncherState>((set, get) => ({
  ready: false,
  fatal: null,
  profiles: [],
  presets: [],
  accounts: [],
  servers: [],
  sessions: [],
  settings: {
    memoryMb: 4096,
    javaPath: null,
    mcpEnabled: false,
    mcpPort: 47821,
    mcpToken: "",
    closeOnLaunch: false,
    downloadConcurrency: 6,
    developerMode: false,
    accentColor: DEFAULT_ACCENT,
    discordPresence: true,
  },
  activeProfile: null,
  activeAccount: null,
  dataDir: "",
  progress: {},
  statuses: {},
  toasts: [],
  pendingSkin: null,
  crashedProfiles: {},

  setPendingSkin: (path) => set({ pendingSkin: path }),

  refresh: async () => {
    try {
      const data = await api.bootstrap();
      applyAccent(data.settings.accentColor);
      set({
        ready: true,
        fatal: null,
        profiles: data.profiles,
        presets: data.presets,
        accounts: data.accounts,
        servers: data.servers,
        sessions: data.sessions,
        settings: data.settings,
        activeProfile: data.activeProfile,
        activeAccount: data.activeAccount,
        dataDir: data.dataDir,
      });
    } catch (error) {
      set({ ready: true, fatal: String(error) });
    }
  },

  setProgress: (value) =>
    set((state) => ({
      progress: { ...state.progress, [value.profileId]: value },
      profiles: value.done
        ? state.profiles.map((p) =>
            p.id === value.profileId ? { ...p, installed: !value.error } : p,
          )
        : state.profiles,
    })),

  setStatuses: (values) =>
    set((state) => {
      const statuses = { ...state.statuses };
      for (const status of values) statuses[status.id] = status;
      return { statuses };
    }),

  toast: (message, kind = "info") => {
    const id = ++toastId;
    set((state) => ({ toasts: [...state.toasts, { id, message, kind }] }));
    window.setTimeout(() => get().dismissToast(id), kind === "error" ? 7000 : 3800);
  },

  dismissToast: (id) =>
    set((state) => ({ toasts: state.toasts.filter((t) => t.id !== id) })),

  markCrashed: (profileId, code) =>
    set((state) => ({
      crashedProfiles: { ...state.crashedProfiles, [profileId]: code },
    })),

  clearCrashed: (profileId) =>
    set((state) => {
      if (!(profileId in state.crashedProfiles)) return state;
      const crashedProfiles = { ...state.crashedProfiles };
      delete crashedProfiles[profileId];
      return { crashedProfiles };
    }),
}));

export const activeProfile = (state: LauncherState): Profile | undefined =>
  state.profiles.find((p) => p.id === state.activeProfile) ?? state.profiles[0];

export const activeAccount = (state: LauncherState): Account | undefined =>
  state.accounts.find((a) => a.id === state.activeAccount) ?? state.accounts[0];

export function formatPlaytime(seconds: number): string {
  if (!seconds) return "0m";
  const hours = Math.floor(seconds / 3600);
  const minutes = Math.floor((seconds % 3600) / 60);
  if (hours > 0) return `${hours}h ${minutes}m`;
  return `${minutes}m`;
}

export function relativeTime(timestamp: number | null): string {
  if (!timestamp) return "never";
  const delta = Date.now() - timestamp;
  const minutes = Math.floor(delta / 60000);
  if (minutes < 1) return "just now";
  if (minutes < 60) return `${minutes}m ago`;
  const hours = Math.floor(minutes / 60);
  if (hours < 24) return `${hours}h ago`;
  const days = Math.floor(hours / 24);
  if (days < 30) return `${days}d ago`;
  return new Date(timestamp).toLocaleDateString();
}
