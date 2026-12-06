import { listen } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import {
  AlertCircle,
  CheckCircle2,
  FileArchive,
  Info,
  PackageOpen,
  ShieldAlert,
} from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { AccountModal } from "./components/AccountModal";
import { AppShell } from "./components/AppShell";
import { CrashDialog } from "./components/CrashDialog";
import { PreflightDialog } from "./components/PreflightDialog";
import { Spinner } from "./components/ui";
import { api } from "./api";
import { popPresence, pushPresence, setBasePresence } from "./lib/presence";
import { describeProfile } from "./lib/profileLabel";
import { HostingPage } from "./pages/HostingPage";
import { ModsPage } from "./pages/ModsPage";
import { PlayPage } from "./pages/PlayPage";
import { PresetsPage } from "./pages/PresetsPage";
import { ProfileDetailPage } from "./pages/ProfileDetailPage";
import { ProfilesPage } from "./pages/ProfilesPage";
import { ServersPage } from "./pages/ServersPage";
import { SettingsPage } from "./pages/SettingsPage";
import { SkinsPage } from "./pages/SkinsPage";
import { StatsPage } from "./pages/StatsPage";
import { useLauncher } from "./store";
import type {
  CrashInfo,
  InstallProgress,
  PreflightEvent,
  PreflightReport,
} from "./types";

/** Stable identity of the set of problems, independent of their order. */
function preflightSignature(report: PreflightReport): string {
  return [...report.issues]
    .map((issue) => `${issue.severity}:${issue.id}`)
    .sort()
    .join("|");
}

export type Page =
  | "play"
  | "profiles"
  | "profile"
  | "presets"
  | "mods"
  | "skins"
  | "servers"
  | "stats"
  | "hosting"
  | "settings";

export default function App() {
  const ready = useLauncher((s) => s.ready);
  const fatal = useLauncher((s) => s.fatal);
  const toasts = useLauncher((s) => s.toasts);
  const dismissToast = useLauncher((s) => s.dismissToast);
  const refresh = useLauncher((s) => s.refresh);
  const setProgress = useLauncher((s) => s.setProgress);
  const toast = useLauncher((s) => s.toast);
  const markCrashed = useLauncher((s) => s.markCrashed);
  const clearCrashed = useLauncher((s) => s.clearCrashed);
  // A stable string: bootstrap returns new arrays every refresh, and this App
  // re-renders every page. Presence needs the names, not the identities.
  const presenceSignature = useLauncher((s) =>
    [
      s.profiles.map((profile) => `${profile.id}:${profile.name}:${profile.loader}:${profile.minecraft}`).join(","),
      s.presets.length,
      s.accounts.map((account) => account.name).join(","),
      s.activeAccount ?? "",
      s.servers.length,
    ].join("|"),
  );

  const [page, setPage] = useState<Page>("play");
  const pageRef = useRef<Page>("play");
  pageRef.current = page;
  const skinReturn = useRef<Page>("play");
  // Skins returns where it was opened from, like nrc's pop().
  const navigate = (next: Page) => {
    if (next === "skins" && page !== "skins") skinReturn.current = page;
    setPage(next);
  };
  const [profileId, setProfileId] = useState<string | null>(null);
  const [accountOpen, setAccountOpen] = useState(false);
  const [crash, setCrash] = useState<CrashInfo | null>(null);
  const [preflight, setPreflight] = useState<PreflightEvent | null>(null);
  const [preflightNotice, setPreflightNotice] = useState<PreflightEvent | null>(null);
  const [dragging, setDragging] = useState(false);

  // Discord follows the page; dialogs and pages refine this with usePresence.
  useEffect(() => {
    const { profiles, presets, accounts, servers, activeAccount } = useLauncher.getState();
    const profile = profiles.find((item) => item.id === profileId);
    const account = accounts.find((item) => item.id === activeAccount) ?? accounts[0];
    switch (page) {
      case "play":
        setBasePresence("In the launcher", "Ready to play");
        break;
      case "profiles":
        setBasePresence(
          "Browsing profiles",
          `${profiles.length} profile${profiles.length === 1 ? "" : "s"}`,
        );
        break;
      case "profile":
        setBasePresence(
          "Looking at a profile",
          profile ? describeProfile(profile) : "",
        );
        break;
      case "presets":
        setBasePresence(
          "Browsing presets",
          `${presets.length} modpack${presets.length === 1 ? "" : "s"}`,
        );
        break;
      case "mods":
        setBasePresence("Browsing mods", "Discovering new mods");
        break;
      case "skins":
        setBasePresence("Changing a skin", account ? account.name : "No account yet");
        break;
      case "servers":
        setBasePresence("Browsing servers", `${servers.length} saved`);
        break;
      case "stats":
        setBasePresence("Checking stats", "Playtime and sessions");
        break;
      case "hosting":
        setBasePresence("Opening a hosting panel", "Aternos or exaroton");
        break;
      case "settings":
        setBasePresence("In settings", "Launcher preferences");
        break;
    }
  }, [page, profileId, presenceSignature]);

  useEffect(() => {
    void refresh();
    const unlisteners: Array<() => void> = [];
    void listen<InstallProgress>("install-progress", (event) => {
      setProgress(event.payload);
      // Manual installs and launch preparation both stream progress; a running
      // game overrides this in the backend.
      if (event.payload.done) popPresence("install");
      else pushPresence("install", "Installing a profile", event.payload.message);
    }).then((un) => unlisteners.push(un));
    void listen<{
      profileId: string;
      runId?: string;
      name?: string;
      code: number | null;
      stopped?: boolean;
    }>("game-exited", (event) => {
      const { profileId: endedProfile, runId, name, code, stopped } = event.payload;
      void refresh();
      if (stopped) {
        clearCrashed(endedProfile);
        toast("Game stopped", "info");
        return;
      }
      if (code === 0) {
        clearCrashed(endedProfile);
        toast("Game closed", "info");
        return;
      }
      markCrashed(endedProfile, code);
      // The backend waits for the log pumps; this extra beat covers slower
      // disks before the dialog reads the crash report.
      window.setTimeout(() => {
        void api
          .crashInfo(endedProfile, runId)
          .then((info) => setCrash({ ...info, code }))
          .catch(() =>
            setCrash({
              profileId: endedProfile,
              runId: runId ?? null,
              name: name ?? "Minecraft",
              code,
              reason: "Minecraft exited unexpectedly",
              details: [],
              logTail: "",
              logFile: null,
              crashReport: null,
            }),
          );
      }, 400);
    }).then((un) => unlisteners.push(un));
    // The launch is never blocked by the compatibility check. A compact notice
    // offers the full report; ignoring it stores the error count on the profile.
    void listen<PreflightEvent>("preflight-issues", (event) => {
      const profile = useLauncher
        .getState()
        .profiles.find((item) => item.id === event.payload.profileId);
      if (
        profile &&
        profile.ignoredPreflightSignature === preflightSignature(event.payload.report)
      ) {
        return;
      }
      setPreflightNotice(event.payload);
    }).then((un) => unlisteners.push(un));
    void listen("state-changed", () => void refresh()).then((un) => unlisteners.push(un));
    void listen("packs-changed", () => void refresh()).then((un) => unlisteners.push(un));

    // File drops are delivered by the webview, not the DOM. Every supported
    // file type goes through the same importer as the picker buttons.
    let dropListener: (() => void) | undefined;
    void getCurrentWebview()
      .onDragDropEvent(async (event) => {
        if (event.payload.type === "enter" || event.payload.type === "over") {
          setDragging(true);
          return;
        }
        if (event.payload.type === "leave") {
          setDragging(false);
          return;
        }
        if (event.payload.type !== "drop") return;
        setDragging(false);
        const paths = event.payload.paths ?? [];
        if (paths.length > 0) {
          pushPresence(
            "drop",
            "Importing files",
            `${paths.length} dropped file${paths.length === 1 ? "" : "s"}`,
          );
        }
        const target = useLauncher.getState();
        const activeId = target.activeProfile ?? target.profiles[0]?.id;
        const active = target.profiles.find((profile) => profile.id === activeId);
        let importedProfiles = 0;
        let importedPresets = 0;
        let importedMods = 0;
        let importedResources = 0;
        const errors: string[] = [];
        for (const path of paths) {
          const lower = path.toLowerCase();
          const pack = [".mrpack", ".noriskpack", ".weave", ".weavepack"].some(
            (extension) => lower.endsWith(extension),
          );
          try {
            if (lower.endsWith(".png")) {
              useLauncher.getState().setPendingSkin(path);
              skinReturn.current = pageRef.current;
              setPage("skins");
            } else if (lower.endsWith(".json")) {
              await api.importPreset(path);
              importedPresets += 1;
            } else if (pack) {
              await api.importPack(path);
              importedProfiles += 1;
            } else if (lower.endsWith(".jar") || lower.endsWith(".jar.disabled")) {
              if (!active) throw new Error("Create a profile before dropping mods");
              await api.importLocalMods(active.id, [path]);
              importedMods += 1;
            } else if (lower.endsWith(".zip")) {
              // A zip may be a resource pack, a shader pack or a modpack. Try
              // the pack parser first, then the pack file rules.
              try {
                await api.importPack(path);
                importedProfiles += 1;
              } catch {
                if (!active) throw new Error("Create a profile before dropping resource packs");
                await api.importResource(active.id, path);
                importedResources += 1;
              }
            } else {
              errors.push(`${path.split(/[\\/]/).pop()}: unsupported file`);
            }
          } catch (error) {
            errors.push(String(error));
          }
        }
        popPresence("drop");
        await refresh();
        if (importedProfiles > 0) {
          toast(
            `${importedProfiles} profile${importedProfiles === 1 ? "" : "s"} imported`,
            "success",
          );
          setPage("profiles");
        }
        if (importedPresets > 0) {
          toast(
            `${importedPresets} preset${importedPresets === 1 ? "" : "s"} imported`,
            "success",
          );
          setPage("presets");
        }
        if (importedMods > 0) toast(`${importedMods} mod${importedMods === 1 ? "" : "s"} added`, "success");
        if (importedResources > 0) toast(`${importedResources} pack${importedResources === 1 ? "" : "s"} added`, "success");
        for (const error of errors) toast(error, "error");
      })
      .then((un) => {
        dropListener = un;
      })
      .catch(() => undefined);

    return () => {
      unlisteners.forEach((un) => un());
      dropListener?.();
    };
  }, [refresh, setProgress, toast, markCrashed, clearCrashed]);

  function openProfile(id: string) {
    setProfileId(id);
    setPage("profile");
  }

  if (!ready) {
    return (
      <div className="flex h-screen items-center justify-center bg-window">
        <Spinner size={22} />
      </div>
    );
  }

  return (
    <AppShell
      page={page}
      onNavigate={navigate}
      onOpenAccount={() => setAccountOpen(true)}
      onOpenInstances={() =>
        void api.openInstancesWindow().catch((error) => toast(String(error), "error"))
      }
    >
      <div key={page} className="animate-page h-full overflow-y-auto">
        {fatal && (
          <div className="mx-6 mt-5 flex items-start gap-2 rounded-lg border border-[#5A1F22] bg-[#2B1517] px-3 py-2.5 text-[12px] text-[#FF8F88]">
            <AlertCircle size={15} className="mt-0.5 flex-none" />
            <span>Launcher state could not be loaded: {fatal}</span>
          </div>
        )}

        {page === "play" && (
          <PlayPage
            onOpenProfile={openProfile}
            onOpenAccount={() => setAccountOpen(true)}
            onNavigate={navigate}
          />
        )}
        {page === "profiles" && <ProfilesPage onOpenProfile={openProfile} />}
        {page === "profile" && profileId && (
          <ProfileDetailPage
            profileId={profileId}
            onBack={() => setPage("profiles")}
            onOpenPresets={() => setPage("presets")}
          />
        )}
        {page === "presets" && <PresetsPage onOpenProfile={openProfile} />}
        {page === "mods" && <ModsPage />}
        {page === "skins" && (
          <SkinsPage
            onOpenAccount={() => setAccountOpen(true)}
            onDone={() => setPage(skinReturn.current)}
          />
        )}
        {page === "servers" && <ServersPage onOpenProfile={openProfile} />}
        {page === "stats" && <StatsPage />}
        {page === "hosting" && <HostingPage />}
        {page === "settings" && <SettingsPage />}
      </div>

      {preflightNotice && (
        <div className="fixed left-1/2 top-[92px] z-[68] w-[min(540px,calc(100vw-32px))] -translate-x-1/2 animate-pop rounded-xl border border-[#5A3B1F] bg-[#201A11] px-4 py-3 shadow-[0_18px_50px_rgba(0,0,0,0.55)]">
          <div className="flex items-center gap-3">
            <ShieldAlert size={18} className="flex-none text-gold" />
            <p className="min-w-0 flex-1 text-[12.5px] leading-snug text-[#F0D6AE]">
              {preflightNotice.report.errors} error
              {preflightNotice.report.errors === 1 ? "" : "s"}{" "}
              {preflightNotice.report.errors === 1 ? "has" : "have"} been found in this
              profile
            </p>
            <button
              onClick={() => {
                setPreflight(preflightNotice);
                setPreflightNotice(null);
              }}
              className="flex-none rounded-md border border-[#6A4A25] px-2.5 py-1.5 text-[11px] text-[#F0D6AE] transition-colors hover:bg-[#2C2214]"
            >
              Review fixes
            </button>
            <button
              onClick={() => {
                const notice = preflightNotice;
                setPreflightNotice(null);
                void api
                  .ignorePreflight(
                    notice.profileId,
                    notice.report.errors,
                    preflightSignature(notice.report),
                  )
                  .then(() => {
                    void refresh();
                    toast("Warning ignored — manage it in the profile settings", "info");
                  })
                  .catch((error) => toast(String(error), "error"));
              }}
              className="flex-none rounded-md bg-[#F0D6AE] px-2.5 py-1.5 text-[11px] font-medium text-[#231A0D] transition-colors hover:bg-[#FFE3BB]"
            >
              Ignore
            </button>
          </div>
        </div>
      )}

      <AccountModal open={accountOpen} onClose={() => setAccountOpen(false)} />
      <CrashDialog info={crash} onClose={() => setCrash(null)} />
      <PreflightDialog
        info={preflight}
        onClose={() => setPreflight(null)}
        onRefresh={refresh}
      />

      {dragging && (
        <div className="pointer-events-none fixed inset-0 z-[70] flex items-center justify-center bg-black/60 p-8 backdrop-blur-[2px]">
          <div className="w-full max-w-[560px] rounded-2xl border-2 border-dashed border-accent/70 bg-[#101A20]/95 px-8 py-12 text-center shadow-2xl">
            <div className="mb-3 flex justify-center gap-2 text-accent">
              <PackageOpen size={28} />
              <FileArchive size={28} />
            </div>
            <p className="text-[18px] font-medium text-ink">Drop it here</p>
            <p className="mx-auto mt-1 max-w-[380px] text-[12px] leading-relaxed text-dim">
              Profiles and modpacks import as new profiles. Jars go into the active
              profile. Resource packs, shader packs and presets are detected automatically.
              A PNG opens the skin preview.
            </p>
          </div>
        </div>
      )}

      <div className="pointer-events-none fixed bottom-4 right-4 z-[60] flex w-[320px] flex-col gap-2">
        {toasts.map((item) => (
          <button
            key={item.id}
            onClick={() => dismissToast(item.id)}
            className="animate-slide-up pointer-events-auto flex items-start gap-2 rounded-lg border border-[#2F313B] bg-[#1A1B21] px-3 py-2.5 text-left text-[12px] text-soft shadow-xl"
          >
            {item.kind === "error" ? (
              <AlertCircle size={14} className="mt-0.5 flex-none text-[#FF8F88]" />
            ) : item.kind === "success" ? (
              <CheckCircle2 size={14} className="mt-0.5 flex-none text-good" />
            ) : (
              <Info size={14} className="mt-0.5 flex-none text-accent" />
            )}
            <span className="leading-relaxed">{item.message}</span>
          </button>
        ))}
      </div>
    </AppShell>
  );
}
