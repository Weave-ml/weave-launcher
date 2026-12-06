import { save } from "@tauri-apps/plugin-dialog";
import clsx from "clsx";
import {
  ArrowLeft,
  ArrowUpCircle,
  Box,
  Check,
  Download,
  ExternalLink,
  FileArchive,
  FileText,
  FolderOpen,
  GalleryHorizontalEnd,
  History,
  Globe,
  Image,
  Layers,
  Package,
  Play,
  Plus,
  RefreshCw,
  RotateCcw,
  Search,
  ShieldCheck,
  Settings2,
  Square,
  Sun,
  Trash2,
  TriangleAlert,
  Upload,
} from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { api } from "../api";
import { IconPicker, ProfileIcon } from "../components/ProfileIcon";
import { ModInstallModal } from "../components/ModInstallModal";
import { PreflightDialog } from "../components/PreflightDialog";
import { Select } from "../components/Select";
import { Slider } from "../components/Slider";
import { Badge, Button, Card, Field, Modal, Spinner, Toggle } from "../components/ui";
import { usePresence } from "../lib/presence";
import { describeProfile, loaderName } from "../lib/profileLabel";
import { useLauncher } from "../store";
import type {
  InstanceEntry,
  ModHit,
  ModUpdate,
  ModVersion,
  PreflightEvent,
  PreflightReport,
  Profile,
  ProfileMod,
  ProfileSnapshot,
  QuarantinedJar,
  ScanReport,
} from "../types";

const WEAVE_VERSIONS = ["1.21.1"];

const VERSIONS = [
  "26.3",
  "1.21.5",
  "1.21.4",
  "1.21.1",
  "1.21",
  "1.20.6",
  "1.20.4",
  "1.20.1",
  "1.19.4",
  "1.18.2",
  "1.16.5",
  "1.12.2",
];

type NavKey =
  | "mods"
  | "resourcepacks"
  | "shaderpacks"
  | "worlds"
  | "screenshots"
  | "logs"
  | "settings";

const CONTENT_NAV: { key: NavKey; label: string; icon: typeof Package }[] = [
  { key: "mods", label: "Mods", icon: Package },
  { key: "resourcepacks", label: "Resource packs", icon: GalleryHorizontalEnd },
  { key: "shaderpacks", label: "Shader packs", icon: Sun },
];

const WORLD_NAV: { key: NavKey; label: string; icon: typeof Package }[] = [
  { key: "worlds", label: "Worlds", icon: Globe },
  { key: "screenshots", label: "Screenshots", icon: Image },
  { key: "logs", label: "Logs", icon: FileText },
];

const FOLDER_KINDS: Record<string, { icon: string; empty: string }> = {
  resourcepacks: { icon: "resourcepacks", empty: "No resource packs in this instance yet." },
  shaderpacks: { icon: "shaderpacks", empty: "No shader packs in this instance yet." },
  worlds: { icon: "worlds", empty: "No worlds yet. Launch the game and create one." },
  screenshots: { icon: "screenshots", empty: "No screenshots yet." },
};

export function ProfileDetailPage({
  profileId,
  onBack,
  onOpenPresets,
}: {
  profileId: string;
  onBack: () => void;
  onOpenPresets: () => void;
}) {
  const profiles = useLauncher((s) => s.profiles);
  const refresh = useLauncher((s) => s.refresh);
  const toast = useLauncher((s) => s.toast);
  const progress = useLauncher((s) => s.progress);
  const clearCrashed = useLauncher((s) => s.clearCrashed);

  const profile = profiles.find((item) => item.id === profileId) ?? null;
  const [draft, setDraft] = useState<Profile | null>(profile);
  const [nav, setNav] = useState<NavKey>("mods");
  const [sysMem, setSysMem] = useState<{ maxMb: number; totalMb: number; recommendedMb: number } | null>(
    null,
  );
  const [loaders, setLoaders] = useState<string[]>([]);
  const [busy, setBusy] = useState<string | null>(null);
  const [exporting, setExporting] = useState(false);
  const [iconOpen, setIconOpen] = useState(false);
  const [deleteOpen, setDeleteOpen] = useState(false);
  const [presetOpen, setPresetOpen] = useState(false);
  const [preflightInfo, setPreflightInfo] = useState<PreflightEvent | null>(null);
  const [checkingCompat, setCheckingCompat] = useState(false);

  const enabledMods = profile?.mods.filter((mod) => mod.enabled).length ?? 0;
  usePresence(
    nav === "resourcepacks"
      ? "Adding resource packs"
      : nav === "shaderpacks"
        ? "Adding shader packs"
        : nav === "worlds"
          ? "Browsing worlds"
          : nav === "screenshots"
            ? "Looking at screenshots"
            : nav === "logs"
              ? "Reading logs"
              : nav === "settings"
                ? "Tweaking a profile"
                : "Managing mods",
    profile
      ? `${describeProfile(profile)}${nav === "mods" ? ` · ${enabledMods} enabled` : ""}`
      : "",
  );

  useEffect(() => setDraft(profile), [profile]);

  useEffect(() => {
    void api.systemMemory().then(setSysMem).catch(() => undefined);
  }, []);

  useEffect(() => {
    if (!draft) return;
    void api
      .loaderVersions(draft.loader, draft.minecraft)
      .then(setLoaders)
      .catch(() => setLoaders([]));
  }, [draft?.loader, draft?.minecraft]);

  // A jar copied into mods/ by hand has no metadata entry yet. Scan once when
  // the profile is opened; the backend snapshots and refreshes the profile.
  useEffect(() => {
    if (!profile || profile.loader === "vanilla") return;
    void api
      .syncLocalMods(profile.id)
      .then(() => refresh())
      .catch(() => undefined);
  }, [profile?.id, profile?.loader, refresh]);

  useEffect(() => {
    if (!profile || profile.mods.every((mod) => mod.icon)) return;
    void api
      .refreshModIcons(profile.id)
      .then(() => refresh())
      .catch(() => undefined);
  }, [profile?.id, profile?.mods.length]);

  const current = draft ? progress[draft.id] : undefined;

  const saveDraft = useCallback(async () => {
    if (!draft) return;
    try {
      await api.saveProfile(draft);
      await refresh();
    } catch (error) {
      toast(String(error), "error");
    }
  }, [draft, refresh, toast]);

  if (!draft) {
    return (
      <div className="flex h-full items-center justify-center">
        <Spinner />
      </div>
    );
  }

  async function launch() {
    if (!draft) return;
    if (draft.running) {
      await api.stopProfile(draft.id);
      await refresh();
      return;
    }
    setBusy("launch");
    try {
      await api.launchProfile(draft.id);
      // Keep the badge when preparation fails and nothing was launched.
      clearCrashed(draft.id);
      await refresh();
    } catch (error) {
      toast(String(error), "error");
    } finally {
      setBusy(null);
    }
  }

  async function checkCompatibility() {
    if (!draft) return;
    setCheckingCompat(true);
    try {
      const report = await api.preflightProfile(draft.id);
      setPreflightInfo({ profileId: draft.id, report, blocking: false });
    } catch (error) {
      toast(String(error), "error");
    } finally {
      setCheckingCompat(false);
    }
  }

  async function unignorePreflight() {
    if (!draft) return;
    try {
      await api.ignorePreflight(draft.id, 0, "");
      await refresh();
      toast("Compatibility warnings will show at launch again", "info");
    } catch (error) {
      toast(String(error), "error");
    }
  }

  async function install() {
    setBusy("install");
    try {
      await api.installProfile(draft!.id);
      await refresh();
      toast("Profile installed", "success");
    } catch (error) {
      toast(String(error), "error");
    } finally {
      setBusy(null);
    }
  }

  return (
    <div className="flex h-full flex-col">
      <div className="flex h-[62px] flex-none items-center gap-3 border-b border-[#1C1D24] px-5">
        <button
          onClick={onBack}
          className="flex flex-none items-center gap-1.5 text-[11px] uppercase tracking-wider text-dim transition-colors hover:text-ink"
        >
          <ArrowLeft size={13} /> Profiles
        </button>
        <span className="text-[#33363F]">/</span>

        <button
          onClick={() => setIconOpen(true)}
          title="Change the profile icon"
          className="flex-none transition-transform hover:scale-[1.03]"
        >
          <ProfileIcon icon={draft.icon} loader={draft.loader} size={36} />
        </button>

        <input
          value={draft.name}
          onChange={(event) => setDraft({ ...draft!, name: event.target.value })}
          onBlur={() => void saveDraft()}
          className="min-w-0 flex-1 bg-transparent text-[15px] font-medium text-ink outline-none"
        />
        <Badge>{draft.loader}</Badge>
        <Badge>{draft.minecraft}</Badge>
        {draft.running && <Badge tone="good">running</Badge>}

        <div className="flex items-center gap-2">
          <Button variant="secondary" loading={busy === "install"} onClick={() => void install()}>
            <Download size={13} /> Install
          </Button>
          <Button
            variant="secondary"
            onClick={() =>
              void api
                .openInstanceFolder(draft.id, "instance")
                .catch((error) => toast(String(error), "error"))
            }
            title="Open this profile's instance folder"
          >
            <FolderOpen size={13} /> Folder
          </Button>
          <Button variant="secondary" onClick={() => setExporting(true)} title="Export as a modpack">
            <Upload size={13} /> Export
          </Button>
          <Button
            variant="secondary"
            loading={checkingCompat}
            onClick={() => void checkCompatibility()}
            title="Check mod compatibility and open the fixes"
          >
            <ShieldCheck size={13} /> Compatibility
          </Button>
          <Button variant="primary" loading={busy === "launch"} onClick={() => void launch()}>
            {draft.running ? (
              <>
                <Square size={13} /> Stop
              </>
            ) : (
              <>
                <Play size={13} fill="currentColor" /> Launch
              </>
            )}
          </Button>
        </div>
      </div>

      {current && !current.done && (
        <div className="flex-none border-b border-accent/25 bg-accent/[0.06] px-5 py-1.5 text-[11px] text-accent">
          {current.message}
        </div>
      )}

      <div className="flex min-h-0 flex-1">
        <div className="min-w-0 flex-1 overflow-y-auto px-5 py-4">
          {nav === "mods" && (
            <ModsTab
              // remount when the preset changes so the tab follows the newly
              // applied preset instead of staying on "My mods"
              key={draft.presetId ?? "no-preset"}
              profile={draft}
              onRefresh={refresh}
              onOpenPresets={() => setPresetOpen(true)}
            />
          )}
          {nav === "settings" && (
            <SettingsTab
              draft={draft}
              setDraft={setDraft}
              saveDraft={saveDraft}
              sysMem={sysMem}
              loaders={loaders}
              onOpenIcon={() => setIconOpen(true)}
              onOpenPresets={() => setPresetOpen(true)}
              onDelete={() => setDeleteOpen(true)}
              onCheckCompatibility={() => void checkCompatibility()}
              onUnignore={() => void unignorePreflight()}
            />
          )}
          {(nav === "resourcepacks" ||
            nav === "shaderpacks" ||
            nav === "worlds" ||
            nav === "screenshots") && (
            <InstanceFiles profile={draft} kind={nav} />
          )}
          {nav === "logs" && <LogsTab profileId={draft.id} running={draft.running} />}
        </div>

        <aside className="w-[212px] flex-none overflow-y-auto border-l border-[#1C1D24] py-4">
          <RailGroup label="Content">
            {CONTENT_NAV.map((item) => (
              <RailButton
                key={item.key}
                icon={<item.icon size={15} />}
                label={item.label}
                count={item.key === "mods" ? draft.mods.length : undefined}
                active={nav === item.key}
                onClick={() => setNav(item.key)}
              />
            ))}
          </RailGroup>
          <RailGroup label="World">
            {WORLD_NAV.map((item) => (
              <RailButton
                key={item.key}
                icon={<item.icon size={15} />}
                label={item.label}
                active={nav === item.key}
                onClick={() => setNav(item.key)}
              />
            ))}
          </RailGroup>
          <RailGroup label="Profile">
            <RailButton
              icon={<Settings2 size={15} />}
              label="Settings"
              active={nav === "settings"}
              onClick={() => setNav("settings")}
            />
          </RailGroup>
        </aside>
      </div>

      <Modal open={iconOpen} onClose={() => setIconOpen(false)} title="Profile icon" width={360}>
        <IconPicker
          value={draft.icon}
          loader={draft.loader}
          onChange={(icon) => {
            setDraft({ ...draft, icon });
            setIconOpen(false);
            void api
              .saveProfile({ ...draft, icon })
              .then(refresh)
              .catch((error) => toast(String(error), "error"));
          }}
        />
      </Modal>

      <Modal open={deleteOpen} onClose={() => setDeleteOpen(false)} title="Delete profile" width={420}>
        <div className="flex items-start gap-3">
          <span className="mt-0.5 flex h-9 w-9 flex-none items-center justify-center rounded-lg bg-[#2B1517] text-[#FF8F88]">
            <TriangleAlert size={17} />
          </span>
          <div>
            <p className="text-[13px] text-ink">
              Delete <span className="font-medium">{draft.name}</span>?
            </p>
            <p className="mt-1 text-[12px] leading-relaxed text-dim">
              Its instance folder, worlds and mods are removed from disk. This cannot be undone.
            </p>
          </div>
        </div>
        <div className="mt-4 flex justify-end gap-2">
          <Button variant="ghost" onClick={() => setDeleteOpen(false)}>
            Cancel
          </Button>
          <Button
            variant="danger"
            onClick={async () => {
              await api.deleteProfile(draft.id);
              await refresh();
              onBack();
            }}
          >
            <Trash2 size={13} /> Delete
          </Button>
        </div>
      </Modal>

      {presetOpen && (
        <PresetPickerModal
          profile={draft}
          onManage={() => {
            setPresetOpen(false);
            onOpenPresets();
          }}
          onClose={() => setPresetOpen(false)}
          onApplied={async () => {
            await refresh();
            setPresetOpen(false);
          }}
        />
      )}

      {exporting && <ExportModal profile={draft} onClose={() => setExporting(false)} />}
      <PreflightDialog
        info={preflightInfo}
        onClose={() => setPreflightInfo(null)}
        onRefresh={refresh}
      />
    </div>
  );
}

function RailGroup({ label, children }: { label: string; children: React.ReactNode }) {
  return (
    <div className="mb-4">
      <p className="mb-1.5 px-4 text-[9.5px] font-medium uppercase tracking-[0.14em] text-dim">
        {label}
      </p>
      <div className="space-y-0.5 px-2">{children}</div>
    </div>
  );
}

function RailButton({
  icon,
  label,
  count,
  active,
  onClick,
}: {
  icon: React.ReactNode;
  label: string;
  count?: number;
  active: boolean;
  onClick: () => void;
}) {
  return (
    <button
      onClick={onClick}
      className={clsx(
        "flex w-full items-center gap-2.5 rounded-md border px-2.5 py-[7px] text-left transition-colors",
        active
          ? "border-[#2F3A45] bg-[#1A1F26] text-ink"
          : "border-transparent text-muted hover:bg-[#15171D] hover:text-soft",
      )}
    >
      <span className={active ? "text-accent" : "text-dim"}>{icon}</span>
      <span className="flex-1 truncate text-[12px]">{label}</span>
      {typeof count === "number" && count > 0 && (
        <span className="text-[10px] tabular-nums text-dim">{count}</span>
      )}
    </button>
  );
}

/* ----------------------------------------------------------------- mods tab */

function ModsTab({
  profile,
  onRefresh,
  onOpenPresets,
}: {
  profile: Profile;
  onRefresh: () => Promise<void>;
  onOpenPresets: () => void;
}) {
  const toast = useLauncher((s) => s.toast);
  const presets = useLauncher((s) => s.presets);
  const developerMode = useLauncher((s) => s.settings.developerMode);
  // nrc keeps the preset's content apart from the mods the user installs, so
  // they are separate tabs here rather than one mixed list.
  const [view, setView] = useState<"preset" | "custom" | "discover" | "quarantine">(
    profile.presetId ? "preset" : "custom",
  );
  const [filter, setFilter] = useState("");
  const [updates, setUpdates] = useState<ModUpdate[]>([]);
  const [checking, setChecking] = useState(false);
  const [rescanning, setRescanning] = useState(false);
  const [updating, setUpdating] = useState<string | null>(null);
  const [versionTarget, setVersionTarget] = useState<ProfileMod | null>(null);
  const [scanning, setScanning] = useState<string | null>(null);
  const [scanReport, setScanReport] = useState<ScanReport | null>(null);
  const [quarantined, setQuarantined] = useState<QuarantinedJar[]>([]);
  const [quarantineLoading, setQuarantineLoading] = useState(false);
  const [restoring, setRestoring] = useState<string | null>(null);
  const vanilla = profile.loader === "vanilla";

  const loadQuarantine = useCallback(async () => {
    setQuarantineLoading(true);
    try {
      setQuarantined(await api.quarantinedMods(profile.id));
    } catch {
      setQuarantined([]);
    } finally {
      setQuarantineLoading(false);
    }
  }, [profile.id]);

  useEffect(() => {
    void loadQuarantine();
  }, [loadQuarantine]);

  // Re-read on opening the tab so a jar quarantined by an automatic install
  // scan shows up without leaving the profile.
  useEffect(() => {
    if (view === "quarantine") void loadQuarantine();
  }, [view, loadQuarantine]);

  // Mod installation is a dead end for a vanilla profile: there is no loader to
  // put the jars into, so leave the picker if the loader was switched while open.
  useEffect(() => {
    if (!vanilla) return;
    setUpdates([]);
    if (view === "discover") {
      setView(profile.presetId ? "preset" : "custom");
    }
  }, [vanilla, profile.presetId, view]);

  const check = useCallback(
    async (announce = false) => {
      if (profile.mods.length === 0) {
        setUpdates([]);
        setChecking(false);
        return;
      }
      setChecking(true);
      try {
        const found = await api.checkModUpdates(profile.id);
        setUpdates(found);
        if (announce) {
          toast(
            found.length === 0
              ? "Every mod is up to date"
              : `${found.length} update${found.length === 1 ? "" : "s"} found`,
            "success",
          );
        }
      } catch (error) {
        if (announce) toast(String(error), "error");
      } finally {
        setChecking(false);
      }
    },
    [profile.id, profile.mods.length, toast],
  );

  useEffect(() => {
    setUpdates([]);
    void check(false);
  }, [profile.id, check]);

  // Mods that came from the profile's preset are shown apart from the ones the
  // user added by hand, the way nrc separates preset content from local mods.
  const presetKeys = useMemo(() => {
    const preset = presets.find((item) => item.id === profile.presetId);
    const keys = new Set<string>();
    preset?.mods.forEach((mod) => {
      keys.add(mod.slug ? `slug:${mod.slug}` : `name:${mod.name.toLowerCase()}`);
    });
    return keys;
  }, [presets, profile.presetId]);

  const isPresetMod = useCallback(
    (mod: ProfileMod) =>
      mod.fromPreset ||
      presetKeys.has(mod.slug ? `slug:${mod.slug}` : `name:${mod.name.toLowerCase()}`),
    [presetKeys],
  );

  const presetMods = profile.mods.filter(isPresetMod);
  const customMods = profile.mods.filter((mod) => !isPresetMod(mod));

  const mods = (view === "custom" ? customMods : presetMods).filter(
    (mod) =>
      !filter.trim() || mod.name.toLowerCase().includes(filter.trim().toLowerCase()),
  );

  async function runScan(modId?: string) {
    setScanning(modId ?? "all");
    try {
      const report = await api.scanMods(profile.id, modId);
      setScanReport(report);
      await onRefresh();
      await loadQuarantine();
      if (report.malicious > 0) {
        toast(
          `Quarantined ${report.malicious} malicious jar${report.malicious === 1 ? "" : "s"}`,
          "error",
        );
      } else if (report.suspicious > 0) {
        toast(`${report.suspicious} jar${report.suspicious === 1 ? "" : "s"} need review`, "info");
      } else {
        toast(`No threats found in ${report.scanned} jar${report.scanned === 1 ? "" : "s"}`, "success");
      }
    } catch (error) {
      toast(String(error), "error");
    } finally {
      setScanning(null);
    }
  }

  async function restoreJar(item: QuarantinedJar) {
    setRestoring(item.storedName);
    try {
      await api.restoreQuarantinedMod(profile.id, item.storedName);
      await loadQuarantine();
      await onRefresh();
      toast(`${item.fileName} restored and trusted`, "success");
    } catch (error) {
      toast(String(error), "error");
    } finally {
      setRestoring(null);
    }
  }

  async function updateOne(modId: string) {
    setUpdating(modId);
    try {
      await api.updateMod(profile.id, modId);
      setUpdates((current) => current.filter((entry) => entry.modId !== modId));
      await onRefresh();
      toast("Mod updated", "success");
    } catch (error) {
      toast(String(error), "error");
    } finally {
      setUpdating(null);
    }
  }

  const [busyAll, setBusyAll] = useState(false);

  // Preset mods stay on the builds that were tested together (Iris pins an
  // exact Sodium build, for example), so "update all" only touches mods the
  // user added. Individual updates are still one click away.
  const updatable = updates.filter((entry) => {
    const mod = profile.mods.find((item) => item.id === entry.modId);
    return mod ? !isPresetMod(mod) : false;
  });

  async function updateAll() {
    if (updatable.length === 0) return;
    setBusyAll(true);
    let done = 0;
    for (const entry of updatable) {
      try {
        await api.updateMod(profile.id, entry.modId);
        done += 1;
        setUpdates((current) => current.filter((item) => item.modId !== entry.modId));
      } catch (error) {
        toast(`${entry.name}: ${String(error)}`, "error");
      }
    }
    await onRefresh();
    setBusyAll(false);
    if (done > 0) toast(`Updated ${done} mod${done === 1 ? "" : "s"}`, "success");
  }

  return (
    <div className="space-y-3">
      {profile.loader === "vanilla" && (
        <div className="rounded-lg border border-[#24262F] bg-[#14151B] px-3 py-2 text-[11.5px] leading-relaxed text-dim">
          Vanilla profiles load no mods. Switch this profile to Fabric or NeoForge in
          Settings to use the mods below.
        </div>
      )}
      <div className="flex flex-wrap items-center gap-2">
        <div className="flex items-center gap-1 rounded-lg border border-[#24262F] bg-[#13141A] p-0.5">
          <button
            onClick={() => setView("preset")}
            className={clsx(
              "rounded-md px-3 py-1.5 text-[11.5px] transition-colors",
              view === "preset" ? "bg-[#22242D] text-ink" : "text-dim hover:text-soft",
            )}
          >
            Preset mods ({presetMods.length})
          </button>
          <button
            onClick={() => setView("custom")}
            className={clsx(
              "rounded-md px-3 py-1.5 text-[11.5px] transition-colors",
              view === "custom" ? "bg-[#22242D] text-ink" : "text-dim hover:text-soft",
            )}
          >
            My mods ({customMods.length})
          </button>
          {!vanilla && (
            <button
              onClick={() => setView("discover")}
              className={clsx(
                "rounded-md px-3 py-1.5 text-[11.5px] transition-colors",
                view === "discover" ? "bg-[#22242D] text-ink" : "text-dim hover:text-soft",
              )}
            >
              Add mods
            </button>
          )}
          <button
            onClick={() => setView("quarantine")}
            className={clsx(
              "flex items-center gap-1.5 rounded-md px-3 py-1.5 text-[11.5px] transition-colors",
              view === "quarantine"
                ? "bg-[#22242D] text-ink"
                : "text-dim hover:text-soft",
            )}
          >
            Quarantined ({quarantined.length})
            {quarantined.length > 0 && (
              <TriangleAlert size={11} className="text-gold" />
            )}
          </button>
        </div>

        {view !== "discover" && view !== "quarantine" && (
          <>
            <div className="relative min-w-[180px] flex-1">
              <Search
                size={13}
                className="pointer-events-none absolute left-3 top-1/2 -translate-y-1/2 text-dim"
              />
              <input
                className="input h-8 pl-8 text-[12px]"
                placeholder="Filter installed mods"
                value={filter}
                onChange={(event) => setFilter(event.target.value)}
              />
            </div>
            {!vanilla && (
              <>
                <Button
                  variant="primary"
                  className="!h-8 !text-[11.5px]"
                  onClick={() => setView("discover")}
                >
                  <Plus size={12} /> Add mods
                </Button>
                <Button
                  variant="secondary"
                  className="!h-8 !text-[11.5px]"
                  loading={scanning === "all"}
                  disabled={scanning !== null}
                  onClick={() => void runScan()}
                  title="Scan every jar in this modpack, including disabled ones"
                >
                  <ShieldCheck size={12} /> Scan mods
                </Button>
                <Button
                  variant="secondary"
                  className="!h-8 !text-[11.5px]"
                  loading={rescanning}
                  onClick={async () => {
                    setRescanning(true);
                    try {
                      await api.syncLocalMods(profile.id);
                      await onRefresh();
                      toast("Mods folder rescanned", "success");
                    } catch (error) {
                      toast(String(error), "error");
                    } finally {
                      setRescanning(false);
                    }
                  }}
                  title="Scan mods/ again for jars copied in by hand"
                >
                  <RefreshCw size={12} /> Rescan
                </Button>
                <Button
                  variant="secondary"
                  className="!h-8 !text-[11.5px]"
                  loading={checking}
                  onClick={() => void check(true)}
                >
                  <RefreshCw size={12} /> Check updates
                </Button>
                {updatable.length > 0 && (
                  <Button
                    variant="primary"
                    className="!h-8 !text-[11.5px]"
                    loading={busyAll}
                    onClick={() => void updateAll()}
                  >
                    <ArrowUpCircle size={12} /> Update all ({updatable.length})
                  </Button>
                )}
              </>
            )}
          </>
        )}
      </div>

      {updatable.length > 0 && view !== "discover" && view !== "quarantine" && (
        <div className="rounded-lg border border-accent/25 bg-accent/[0.06] px-3 py-2 text-[11.5px] text-accent">
          {updatable.length} mod{updatable.length === 1 ? "" : "s"} can be updated.
        </div>
      )}

      {view === "quarantine" ? (
        <QuarantineList
          items={quarantined}
          loading={quarantineLoading}
          restoring={restoring}
          onRestore={(item) => void restoreJar(item)}
        />
      ) : view !== "discover" ? (
        <div className="space-y-1">
          {mods.map((mod) => {
            // preset builds are deliberately pinned, so never badge them here
            const update = updatable.find((entry) => entry.modId === mod.id);
            return (
              <div
                key={mod.id}
                className="flex items-center gap-2.5 rounded-lg border border-transparent px-2 py-1.5 transition-colors hover:border-[#22232C] hover:bg-[#14151C]"
              >
                <ModIcon mod={mod} />
                <div className="min-w-0 flex-1">
                  <div className="flex min-w-0 items-center gap-2">
                    <p className="truncate text-[12.5px] text-ink">{mod.name}</p>
                    {update && <Badge tone="accent">update {update.latest}</Badge>}
                    {!mod.enabled && <Badge>disabled</Badge>}
                  </div>
                  <p className="truncate text-[10.5px] text-dim">
                    {mod.version ?? (mod.versionId ? "pinned build" : "latest compatible")}
                    {mod.source === "curseforge" ? " · CurseForge" : ""}
                  </p>
                </div>
                {update && (
                  <Button
                    variant="ghost"
                    className="!px-2 !py-1 !text-[10.5px] !text-accent"
                    loading={updating === mod.id}
                    onClick={() => void updateOne(mod.id)}
                  >
                    Update
                  </Button>
                )}
                <button
                  title="Scan this jar for malware"
                  disabled={scanning !== null}
                  onClick={() => void runScan(mod.id)}
                  className="rounded-md p-1.5 text-dim transition-colors hover:bg-[#13252B] hover:text-accent disabled:opacity-50"
                >
                  {scanning === mod.id ? (
                    <RefreshCw size={13} className="animate-spin" />
                  ) : (
                    <ShieldCheck size={13} />
                  )}
                </button>
                {(!isPresetMod(mod) || developerMode) && (
                  <button
                    onClick={() => setVersionTarget(mod)}
                    className="rounded-md border border-[#2A2C36] px-2 py-1 text-[10px] text-soft transition-colors hover:border-accent/50 hover:text-accent"
                  >
                    Version
                  </button>
                )}
                <Toggle
                  checked={mod.enabled}
                  onChange={async () => {
                    await api.toggleMod(profile.id, mod.id);
                    await onRefresh();
                  }}
                />
                {(!isPresetMod(mod) || developerMode) && (
                  <button
                    title="Remove"
                    onClick={async () => {
                      await api.removeMod(profile.id, mod.id);
                      await onRefresh();
                    }}
                    className="rounded-md p-1.5 text-dim transition-colors hover:bg-[#2B1517] hover:text-[#FF8F88]"
                  >
                    <Trash2 size={13} />
                  </button>
                )}
              </div>
            );
          })}
          {mods.length === 0 && (
            <div className="rounded-lg border border-dashed border-[#2A2C36] px-4 py-10 text-center">
              <Box size={22} className="mx-auto mb-2 text-dim" />
              <p className="text-[13px] text-soft">
                {filter.trim()
                  ? "No mods match that filter"
                  : view === "preset"
                    ? profile.presetId
                      ? "No preset mods installed"
                      : "No preset applied"
                    : "Nothing added by hand yet"}
              </p>
              <p className="mx-auto mt-1 max-w-sm text-[11.5px] leading-relaxed text-dim">
                {filter.trim()
                  ? "Try a shorter search."
                  : view === "preset"
                    ? profile.presetId
                      ? "Install or reapply the preset to restore the mods it ships with."
                      : "Apply a preset to fill this profile with a mod set tested together."
                    : vanilla
                      ? "This profile is vanilla — switch the loader in Settings to add mods."
                      : "Search Modrinth or CurseForge and install an exact build."}
              </p>
              {(view === "preset" || !vanilla) && (
                <div className="mt-3 flex justify-center gap-2">
                  {view === "preset" ? (
                    <Button variant="primary" onClick={onOpenPresets}>
                      <Layers size={13} /> Apply a preset
                    </Button>
                  ) : (
                    <Button variant="primary" onClick={() => setView("discover")}>
                      <Plus size={13} /> Add mods
                    </Button>
                  )}
                </div>
              )}
            </div>
          )}
        </div>
      ) : (
        <DiscoverMods profile={profile} onRefresh={onRefresh} />
      )}

      {versionTarget && (
        <VersionModal
          profile={profile}
          mod={versionTarget}
          onClose={() => setVersionTarget(null)}
          onPicked={async (versionId) => {
            try {
              await api.setModVersion(profile.id, versionTarget.id, versionId);
              await onRefresh();
              toast("Mod version changed", "success");
              setVersionTarget(null);
            } catch (error) {
              toast(String(error), "error");
            }
          }}
        />
      )}

      {scanReport && (
        <ScanReportModal report={scanReport} onClose={() => setScanReport(null)} />
      )}
    </div>
  );
}

function QuarantineList({
  items,
  loading,
  restoring,
  onRestore,
}: {
  items: QuarantinedJar[];
  loading: boolean;
  restoring: string | null;
  onRestore: (item: QuarantinedJar) => void;
}) {
  return (
    <div className="space-y-2">
      <div className="rounded-lg border border-[#4A3B18] bg-[#241C0F] px-3 py-2 text-[11.5px] leading-relaxed text-gold">
        Restoring a jar puts it back in <code>mods/</code> and trusts that exact file
        (name and size), so future scans skip it. Only restore jars you know are safe.
      </div>
      {loading && items.length === 0 ? (
        <div className="flex items-center justify-center gap-2 rounded-lg border border-dashed border-[#2A2C36] px-4 py-10 text-[12px] text-dim">
          <Spinner size={14} /> Reading quarantine…
        </div>
      ) : items.length === 0 ? (
        <div className="rounded-lg border border-dashed border-[#2A2C36] px-4 py-10 text-center">
          <ShieldCheck size={22} className="mx-auto mb-2 text-good" />
          <p className="text-[13px] text-soft">Nothing is quarantined</p>
          <p className="mx-auto mt-1 max-w-sm text-[11.5px] leading-relaxed text-dim">
            Confirmed threats from a scan are moved here instead of being deleted.
            You can restore a false positive from this tab.
          </p>
        </div>
      ) : (
        items.map((item) => (
          <div
            key={item.storedName}
            className="flex items-center gap-2.5 rounded-lg border border-transparent px-2 py-1.5 transition-colors hover:border-[#22232C] hover:bg-[#14151C]"
          >
            <div className="flex h-8 w-8 flex-none items-center justify-center rounded-md border border-[#3A2D18] bg-[#211A10] text-gold">
              <FileArchive size={14} />
            </div>
            <div className="min-w-0 flex-1">
              <p className="truncate text-[12.5px] text-ink">{item.fileName}</p>
              <p className="truncate text-[10.5px] text-dim">
                {(item.size / (1024 * 1024)).toFixed(1)} MB
                {item.quarantinedAt > 0
                  ? ` · quarantined ${new Date(item.quarantinedAt).toLocaleString()}`
                  : ""}
              </p>
            </div>
            <Button
              variant="secondary"
              className="!h-8 !text-[11.5px]"
              loading={restoring === item.storedName}
              disabled={restoring !== null && restoring !== item.storedName}
              onClick={() => onRestore(item)}
              title="Put this jar back in mods/ and trust it"
            >
              <RotateCcw size={12} /> Restore
            </Button>
          </div>
        ))
      )}
    </div>
  );
}

function ScanReportModal({ report, onClose }: { report: ScanReport; onClose: () => void }) {
  const findings = report.results.filter((result) => result.verdict !== "clean");
  return (
    <Modal open onClose={onClose} title="Jar security scan" width={720}>
      <div className="space-y-3">
        <div
          className={clsx(
            "flex items-start gap-2 rounded-lg border px-3 py-2 text-[12px] leading-relaxed",
            report.malicious > 0
              ? "border-[#4A2024] bg-[#211214] text-[#FFB4AE]"
              : report.suspicious > 0
                ? "border-[#4A3B18] bg-[#241C0F] text-gold"
                : "border-[#1E4030] bg-[#10241A] text-good",
          )}
        >
          <ShieldCheck size={15} className="mt-0.5 flex-none" />
          <span>{report.summary}</span>
        </div>

        <div className="grid grid-cols-4 gap-2 text-center">
          {[
            { label: "Scanned", value: report.scanned, tone: "text-ink" },
            { label: "Clean", value: report.clean, tone: "text-good" },
            { label: "Review", value: report.suspicious, tone: "text-gold" },
            { label: "Quarantined", value: report.removed, tone: "text-[#FF8F88]" },
          ].map((item) => (
            <div key={item.label} className="rounded-lg border border-[#24262F] bg-[#14151B] px-2 py-2">
              <p className={clsx("text-[18px] font-semibold tabular-nums", item.tone)}>{item.value}</p>
              <p className="text-[10px] uppercase tracking-wide text-dim">{item.label}</p>
            </div>
          ))}
        </div>

        {findings.length === 0 ? (
          <p className="rounded-lg border border-dashed border-[#2A2C36] px-4 py-6 text-center text-[12px] text-dim">
            Every jar is clean. No known malware markers or dangerous capability chains were found.
          </p>
        ) : (
          <div className="max-h-[360px] space-y-2 overflow-y-auto pr-1">
            {findings.map((result) => (
              <div
                key={`${result.fileName}-${result.modName ?? ""}`}
                className="rounded-lg border border-[#24262F] bg-[#13141A] px-3 py-2.5"
              >
                <div className="flex flex-wrap items-center gap-2">
                  <p className="min-w-0 flex-1 truncate text-[12.5px] text-ink">
                    {result.modName ?? result.fileName}
                  </p>
                  <Badge
                    tone={
                      result.verdict === "malicious"
                        ? "bad"
                        : result.verdict === "suspicious"
                          ? "gold"
                          : "good"
                    }
                  >
                    {result.verdict}
                  </Badge>
                  {result.removed && <Badge tone="accent">quarantined</Badge>}
                </div>
                <p className="mt-0.5 truncate text-[10px] text-dim">
                  {result.fileName}
                  {result.sha256 ? ` · sha256 ${result.sha256.slice(0, 12)}…` : ""}
                </p>
                <div className="mt-2 space-y-1.5">
                  {result.findings.map((finding) => (
                    <div key={finding.code} className="rounded-md bg-[#191A21] px-2.5 py-1.5">
                      <p
                        className={clsx(
                          "text-[11.5px]",
                          finding.severity === "malicious" ? "text-[#FFB4AE]" : "text-gold",
                        )}
                      >
                        {finding.title}
                      </p>
                      <p className="mt-0.5 break-words text-[10.5px] leading-relaxed text-dim">
                        {finding.detail}
                      </p>
                    </div>
                  ))}
                </div>
              </div>
            ))}
          </div>
        )}

        <div className="flex items-center justify-between gap-3 pt-1">
          <p className="text-[10.5px] leading-relaxed text-dim">
            Confirmed threats are moved to <code>.weave-quarantine</code> in the instance; nothing is deleted permanently.
          </p>
          <Button variant="secondary" onClick={onClose}>
            Close
          </Button>
        </div>
      </div>
    </Modal>
  );
}

function PreflightPanel({
  profile,
  onUnignore,
  onOpenFull,
}: {
  profile: Profile;
  onUnignore: () => void;
  onOpenFull: () => void;
}) {
  const [report, setReport] = useState<PreflightReport | null>(null);
  const [checking, setChecking] = useState(false);

  const check = useCallback(async () => {
    setChecking(true);
    try {
      setReport(await api.preflightProfile(profile.id));
    } catch {
      setReport(null);
    } finally {
      setChecking(false);
    }
  }, [profile.id]);

  useEffect(() => {
    setReport(null);
    void check();
  }, [check, profile.mods]);

  if (checking && !report) {
    return (
      <div className="flex items-center gap-2 rounded-lg border border-[#24262F] bg-[#14151B] px-3 py-2 text-[11px] text-dim">
        <RefreshCw size={12} className="animate-spin" /> Checking jar metadata and dependencies…
      </div>
    );
  }
  if (!report) return null;
  if (report.issues.length === 0) {
    return (
      <div className="space-y-2">
        <div className="flex items-center gap-2 rounded-lg border border-[#1E4030] bg-[#10241A] px-3 py-2 text-[11px] text-good">
          <ShieldCheck size={13} /> Compatibility check passed
          <button
            onClick={() => void check()}
            disabled={checking}
            className="ml-auto text-[10.5px] text-dim hover:text-soft"
          >
            Recheck
          </button>
        </div>
        {profile.ignoredPreflightErrors > 0 && (
          <IgnoredNotice count={profile.ignoredPreflightErrors} onUnignore={onUnignore} />
        )}
      </div>
    );
  }

  return (
    <div className="space-y-2">
    <div className="rounded-lg border border-[#5A3B1F] bg-[#241B10] px-3 py-2.5">
      <div className="flex items-center gap-2">
        <TriangleAlert size={13} className="flex-none text-gold" />
        <p className="min-w-0 flex-1 text-[11.5px] text-[#F0D6AE]">{report.summary}</p>
        <Badge tone="gold">{report.errors} errors</Badge>
        <button
          onClick={() => void check()}
          disabled={checking}
          className="text-[10.5px] text-dim hover:text-soft"
        >
          Recheck
        </button>
      </div>
      <div className="mt-2 space-y-1">
        {report.issues.slice(0, 4).map((issue) => (
          <div
            key={issue.id}
            className="flex items-center gap-2 rounded-md bg-[#1A150D] px-2 py-1.5"
          >
            <span className="min-w-0 flex-1 truncate text-[11px] text-soft">
              {issue.title}
            </span>
            {issue.fix && <Badge tone="gold">fixable</Badge>}
          </div>
        ))}
        {report.issues.length > 4 && (
          <p className="px-2 pt-1 text-[10.5px] text-dim">
            and {report.issues.length - 4} more in the full report
          </p>
        )}
      </div>
      <Button
        variant="secondary"
        className="mt-2 !h-7 !px-2.5 !text-[10.5px]"
        onClick={onOpenFull}
      >
        Review and fix
      </Button>
    </div>
    {profile.ignoredPreflightErrors > 0 && (
      <IgnoredNotice count={profile.ignoredPreflightErrors} onUnignore={onUnignore} />
    )}
    </div>
  );
}

function IgnoredNotice({ count, onUnignore }: { count: number; onUnignore: () => void }) {
  return (
    <div className="flex items-center gap-2 rounded-lg border border-[#3D3420] bg-[#1B1710] px-3 py-2 text-[10.5px] text-[#D9C49A]">
      Launch warning ignored ({count} errors).
      <button onClick={onUnignore} className="ml-auto text-accent hover:opacity-80">
        Show again
      </button>
    </div>
  );
}

function ModIcon({ mod }: { mod: ProfileMod }) {
  if (mod.icon) {
    return <img src={mod.icon} alt="" className="h-8 w-8 flex-none rounded object-cover" />;
  }
  return (
    <span className="flex h-8 w-8 flex-none items-center justify-center rounded bg-[#1B1D26] text-[9px] uppercase text-dim">
      {mod.source === "curseforge" ? "cf" : "mr"}
    </span>
  );
}

function DiscoverMods({
  profile,
  onRefresh,
}: {
  profile: Profile;
  onRefresh: () => Promise<void>;
}) {
  const toast = useLauncher((s) => s.toast);
  const [source, setSource] = useState<"modrinth" | "curseforge">("modrinth");
  const [query, setQuery] = useState("");
  const [hits, setHits] = useState<ModHit[]>([]);
  const [loading, setLoading] = useState(true);
  const [picking, setPicking] = useState<ModHit | null>(null);
  const [offset, setOffset] = useState(0);
  const [total, setTotal] = useState(0);
  const [installing, setInstalling] = useState<string | null>(null);

  const search = useCallback(
    async (text: string, nextOffset = 0, append = false) => {
      setLoading(true);
      try {
        const page =
          source === "curseforge"
            ? await api.curseforgeSearch(text, profile.loader, profile.minecraft, nextOffset)
            : await api.searchMods(text, profile.loader, profile.minecraft, nextOffset);
        setHits((current) => (append ? [...current, ...page.hits] : page.hits));
        setTotal(page.total);
        setOffset(nextOffset);
      } catch (error) {
        toast(String(error), "error");
      } finally {
        setLoading(false);
      }
    },
    [profile.loader, profile.minecraft, source, toast],
  );

  // Load popular mods for this target straight away: no empty tab, no forcing a search.
  useEffect(() => {
    setHits([]);
    void search("", 0, false);
  }, [search]);

  async function installLatest(hit: ModHit) {
    setInstalling(hit.projectId);
    try {
      await api.addModLatest(profile.id, hit, source);
      await onRefresh();
      toast(`${hit.title} added`, "success");
    } catch (error) {
      toast(String(error), "error");
    } finally {
      setInstalling(null);
    }
  }

  return (
    <div className="space-y-3">
      <div className="flex flex-wrap gap-2">
        <div className="relative min-w-[200px] flex-1">
          <Search
            size={13}
            className="pointer-events-none absolute left-3 top-1/2 -translate-y-1/2 text-dim"
          />
          <input
            className="input h-9 pl-8"
            placeholder={`Search ${source === "curseforge" ? "CurseForge" : "Modrinth"} for ${profile.loader} ${profile.minecraft}`}
            value={query}
            onChange={(event) => setQuery(event.target.value)}
            onKeyDown={(event) => {
              if (event.key === "Enter") void search(query.trim(), 0, false);
            }}
          />
        </div>
        <Select
          value={source}
          options={[
            { value: "modrinth", label: "Modrinth" },
            { value: "curseforge", label: "CurseForge" },
          ]}
          onChange={(value) => setSource(value as "modrinth" | "curseforge")}
          className="w-[132px] flex-none"
        />
        <Button variant="secondary" loading={loading} onClick={() => void search(query.trim(), 0, false)}>
          Search
        </Button>
      </div>

      {loading && hits.length === 0 ? (
        <div className="flex justify-center py-12">
          <Spinner size={20} />
        </div>
      ) : (
        <div className="grid grid-cols-1 gap-2 xl:grid-cols-2">
          {hits.map((hit) => {
            const installed = profile.mods.some(
              (mod) =>
                mod.slug === hit.slug ||
                (source === "curseforge" && mod.slug === hit.projectId),
            );
            return (
              <Card key={hit.projectId} className="flex items-start gap-3 p-3">
                {hit.iconUrl ? (
                  <img src={hit.iconUrl} alt="" className="h-11 w-11 flex-none rounded-lg" />
                ) : (
                  <span className="h-11 w-11 flex-none rounded-lg bg-[#22232C]" />
                )}
                <div className="min-w-0 flex-1">
                  <p className="truncate text-[12.5px] font-medium text-ink">{hit.title}</p>
                  <p className="line-clamp-2 text-[10.5px] leading-relaxed text-dim">
                    {hit.description}
                  </p>
                  <div className="mt-1.5 flex items-center justify-between">
                    <span className="flex items-center gap-1 text-[10px] text-dim">
                      {hit.downloads.toLocaleString()} downloads
                      {installed && (
                        <span className="ml-1 flex items-center gap-0.5 text-good">
                          <Check size={10} /> installed
                        </span>
                      )}
                    </span>
                    <div className="flex items-center gap-1">
                      <Button
                        variant="secondary"
                        className="!h-7 !px-2 !text-[11px]"
                        onClick={() => setPicking(hit)}
                        title="Choose an exact build"
                      >
                        Version
                      </Button>
                      <Button
                        variant="primary"
                        className="!h-7 !px-2 !text-[11px]"
                        loading={installing === hit.projectId}
                        onClick={() => void installLatest(hit)}
                        title="Install the newest compatible build"
                      >
                        <Plus size={11} /> Install
                      </Button>
                    </div>
                  </div>
                </div>
              </Card>
            );
          })}
        </div>
      )}

      {!loading && hits.length === 0 && (
        <div className="rounded-lg border border-dashed border-[#2A2C36] px-4 py-10 text-center">
          <Search size={20} className="mx-auto mb-2 text-dim" />
          <p className="text-[13px] text-soft">Nothing found</p>
          <p className="mt-1 text-[11.5px] text-dim">
            No {profile.loader} mods matched that for {profile.minecraft}.
          </p>
        </div>
      )}

      {hits.length > 0 && hits.length < total && (
        <div className="flex justify-center pb-2">
          <Button
            variant="ghost"
            loading={loading}
            onClick={() => void search(query.trim(), offset + 20, true)}
          >
            Load more
          </Button>
        </div>
      )}

      {picking && (
        <ModInstallModal
          profile={profile}
          hit={picking}
          source={source}
          onClose={() => setPicking(null)}
          onInstalled={async () => {
            await onRefresh();
            setPicking(null);
          }}
        />
      )}
    </div>
  );
}

/* ------------------------------------------------------------ version modals */

function VersionModal({
  profile,
  mod,
  onClose,
  onPicked,
}: {
  profile: Profile;
  mod: ProfileMod;
  onClose: () => void;
  onPicked: (versionId: string) => void;
}) {
  const [versions, setVersions] = useState<ModVersion[] | null>(null);
  const [error, setError] = useState<string | null>(null);

  usePresence(
    "Looking at a mod",
    `${mod.name} · ${loaderName(profile.loader)} ${profile.minecraft}`,
  );

  useEffect(() => {
    const slug = mod.slug;
    if (!slug) {
      setError("This mod has no project attached, so it can't be updated here.");
      return;
    }
    const request =
      mod.source === "curseforge"
        ? api.curseforgeFiles(slug, profile.loader, profile.minecraft)
        : api.modVersions(slug, profile.loader, profile.minecraft);
    void request.then(setVersions).catch((caught) => setError(String(caught)));
  }, [mod.slug, mod.source, profile.loader, profile.minecraft]);

  return (
    <Modal open onClose={onClose} title={`Versions — ${mod.name}`} width={560}>
      {error && <p className="text-[12px] text-[#FF8F88]">{error}</p>}
      {!versions && !error && (
        <div className="flex justify-center py-6">
          <Spinner />
        </div>
      )}
      {versions && versions.length === 0 && (
        <p className="py-4 text-center text-[12px] text-dim">
          No compatible builds for {profile.loader} {profile.minecraft}.
        </p>
      )}
      <div className="max-h-[320px] space-y-1 overflow-y-auto">
        {versions?.map((version) => (
          <button
            key={version.id}
            onClick={() => onPicked(version.id)}
            className="flex w-full items-center gap-3 rounded-md px-2.5 py-2 text-left transition-colors hover:bg-[#1C1E27]"
          >
            <span className="min-w-0 flex-1">
              <span className="block truncate text-[12px] text-ink">{version.versionNumber}</span>
              <span className="block truncate text-[10px] text-dim">
                {version.versionType} · {version.gameVersions.join(", ")}
              </span>
            </span>
            {version.id === mod.versionId && <Badge tone="accent">installed</Badge>}
          </button>
        ))}
      </div>
    </Modal>
  );
}

/* --------------------------------------------------------------- file lists */

function InstanceFiles({ profile, kind }: { profile: Profile; kind: string }) {
  const toast = useLauncher((s) => s.toast);
  const [entries, setEntries] = useState<InstanceEntry[] | null>(null);
  const [loading, setLoading] = useState(false);
  const [browsing, setBrowsing] = useState(false);

  const load = useCallback(async () => {
    setLoading(true);
    try {
      setEntries(await api.listInstance(profile.id, kind));
    } catch (error) {
      toast(String(error), "error");
      setEntries([]);
    } finally {
      setLoading(false);
    }
  }, [kind, profile.id, toast]);

  useEffect(() => {
    setEntries(null);
    void load();
  }, [load]);

  const meta = FOLDER_KINDS[kind] ?? FOLDER_KINDS.resourcepacks;
  const packKind = kind === "shaderpacks" ? "shader" : "resourcepack";

  if (browsing) {
    return (
      <PackBrowser
        profile={profile}
        kind={packKind}
        onBack={() => setBrowsing(false)}
        onInstalled={load}
      />
    );
  }

  return (
    <div className="space-y-3">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <p className="text-[11.5px] text-dim">
          {entries ? `${entries.length} item${entries.length === 1 ? "" : "s"}` : "Reading folder…"}
        </p>
        <div className="flex gap-2">
          <Button variant="primary" className="!h-8 !text-[11.5px]" onClick={() => setBrowsing(true)}>
            <Plus size={12} /> Add packs
          </Button>
          <Button variant="secondary" className="!h-8 !text-[11.5px]" loading={loading} onClick={() => void load()}>
            <RefreshCw size={12} /> Refresh
          </Button>
          <Button
            variant="secondary"
            className="!h-8 !text-[11.5px]"
            onClick={() => {
              void api
                .openInstanceFolder(profile.id, meta.icon)
                .catch((error) => toast(String(error), "error"));
            }}
          >
            <FolderOpen size={12} /> Open folder
          </Button>
        </div>
      </div>

      {entries === null ? (
        <div className="flex justify-center py-14">
          <Spinner />
        </div>
      ) : entries.length === 0 ? (
        <div className="rounded-lg border border-dashed border-[#2A2C36] px-4 py-12 text-center">
          <FolderOpen size={22} className="mx-auto mb-2 text-dim" />
          <p className="text-[12.5px] text-soft">{meta.empty}</p>
          <p className="mt-1 text-[11px] text-dim">
            Browse Modrinth or CurseForge, or drop files into the instance folder and hit refresh.
          </p>
          <Button variant="primary" className="mt-3 !h-8 !text-[11.5px]" onClick={() => setBrowsing(true)}>
            <Plus size={12} /> Browse packs
          </Button>
        </div>
      ) : (
        <div className="space-y-1">
          {entries.map((entry) => (
            <div
              key={entry.name}
              className="flex items-center gap-2 rounded-md px-2.5 py-1.5 hover:bg-[#14151C]"
            >
              {entry.directory ? (
                <FolderOpen size={13} className="flex-none text-gold" />
              ) : (
                <FileText size={13} className="flex-none text-dim" />
              )}
              <span className="min-w-0 flex-1 truncate text-[12px] text-soft">{entry.name}</span>
              <span className="flex-none text-[10px] text-dim">
                {entry.directory ? "folder" : formatBytes(entry.size)}
              </span>
            </div>
          ))}
        </div>
      )}
    </div>
  );
}

function PackBrowser({
  profile,
  kind,
  onBack,
  onInstalled,
}: {
  profile: Profile;
  kind: "resourcepack" | "shader";
  onBack: () => void;
  onInstalled: () => Promise<void>;
}) {
  const toast = useLauncher((s) => s.toast);
  const [source, setSource] = useState<"modrinth" | "curseforge">("modrinth");
  const [query, setQuery] = useState("");
  const [hits, setHits] = useState<ModHit[]>([]);
  const [loading, setLoading] = useState(true);
  const [picking, setPicking] = useState<ModHit | null>(null);
  const [offset, setOffset] = useState(0);
  const [total, setTotal] = useState(0);
  const [installing, setInstalling] = useState<string | null>(null);
  const label = kind === "shader" ? "shader pack" : "resource pack";

  const search = useCallback(
    async (text: string, nextOffset = 0, append = false) => {
      setLoading(true);
      try {
        const page = await api.searchPacks(text, profile.minecraft, kind, source, nextOffset);
        setHits((current) => (append ? [...current, ...page.hits] : page.hits));
        setTotal(page.total);
        setOffset(nextOffset);
      } catch (error) {
        toast(String(error), "error");
      } finally {
        setLoading(false);
      }
    },
    [kind, profile.minecraft, source, toast],
  );

  useEffect(() => {
    setHits([]);
    void search("", 0, false);
  }, [search]);

  async function installLatest(hit: ModHit) {
    setInstalling(hit.projectId);
    try {
      await api.installPackLatest(profile.id, hit, kind, source);
      await onInstalled();
      toast(`${hit.title} added`, "success");
    } catch (error) {
      toast(String(error), "error");
    } finally {
      setInstalling(null);
    }
  }

  return (
    <div className="space-y-3">
      <div className="flex items-center gap-2">
        <button
          onClick={onBack}
          className="flex items-center gap-1.5 text-[11px] uppercase tracking-wider text-dim transition-colors hover:text-ink"
        >
          <ArrowLeft size={12} /> Installed
        </button>
        <span className="text-[#33363F]">/</span>
        <h2 className="text-[14px] font-medium text-ink">Add {label}s</h2>
        <span className="ml-auto text-[10.5px] text-dim">Minecraft {profile.minecraft}</span>
      </div>

      <div className="flex flex-wrap gap-2">
        <div className="relative min-w-[200px] flex-1">
          <Search
            size={13}
            className="pointer-events-none absolute left-3 top-1/2 -translate-y-1/2 text-dim"
          />
          <input
            className="input h-9 pl-8"
            placeholder={`Search ${source === "curseforge" ? "CurseForge" : "Modrinth"} for ${label}s…`}
            value={query}
            onChange={(event) => setQuery(event.target.value)}
            onKeyDown={(event) => {
              if (event.key === "Enter") void search(query.trim(), 0, false);
            }}
          />
        </div>
        <Select
          value={source}
          options={[
            { value: "modrinth", label: "Modrinth" },
            { value: "curseforge", label: "CurseForge" },
          ]}
          onChange={(value) => setSource(value as "modrinth" | "curseforge")}
          className="w-[132px] flex-none"
        />
        <Button variant="secondary" loading={loading} onClick={() => void search(query.trim(), 0, false)}>
          Search
        </Button>
      </div>

      {loading && hits.length === 0 ? (
        <div className="flex justify-center py-12">
          <Spinner size={20} />
        </div>
      ) : hits.length === 0 ? (
        <div className="rounded-lg border border-dashed border-[#2A2C36] px-4 py-10 text-center">
          <Search size={20} className="mx-auto mb-2 text-dim" />
          <p className="text-[13px] text-soft">Nothing found</p>
          <p className="mt-1 text-[11.5px] text-dim">
            No {label}s matched that for Minecraft {profile.minecraft}.
          </p>
        </div>
      ) : (
        <div className="grid grid-cols-1 gap-2 xl:grid-cols-2">
          {hits.map((hit) => (
            <Card key={hit.projectId} className="flex items-start gap-3 p-3">
              {hit.iconUrl ? (
                <img src={hit.iconUrl} alt="" className="h-11 w-11 flex-none rounded-lg" />
              ) : (
                <span className="h-11 w-11 flex-none rounded-lg bg-[#22232C]" />
              )}
              <div className="min-w-0 flex-1">
                <div className="flex items-center gap-2">
                  <p className="truncate text-[12.5px] font-medium text-ink">{hit.title}</p>
                  <Badge>{hit.author}</Badge>
                </div>
                <p className="line-clamp-2 text-[10.5px] leading-relaxed text-dim">
                  {hit.description}
                </p>
                <div className="mt-1.5 flex items-center justify-between">
                  <span className="flex items-center gap-1 text-[10px] text-dim">
                    <Download size={10} /> {hit.downloads.toLocaleString()}
                  </span>
                  <div className="flex items-center gap-1">
                    <Button
                      variant="secondary"
                      className="!h-7 !px-2 !text-[11px]"
                      onClick={() => setPicking(hit)}
                      title="Choose an exact build"
                    >
                      Version
                    </Button>
                    <Button
                      variant="primary"
                      className="!h-7 !px-2 !text-[11px]"
                      loading={installing === hit.projectId}
                      onClick={() => void installLatest(hit)}
                      title={`Install the newest compatible ${label}`}
                    >
                      <Plus size={11} /> Add
                    </Button>
                  </div>
                </div>
              </div>
            </Card>
          ))}
        </div>
      )}

      {hits.length > 0 && hits.length < total && (
        <div className="flex justify-center pb-2">
          <Button
            variant="ghost"
            loading={loading}
            onClick={() => void search(query.trim(), offset + 20, true)}
          >
            Load more
          </Button>
        </div>
      )}

      {picking && (
        <ModInstallModal
          profile={profile}
          hit={picking}
          source={source}
          kind={kind}
          onClose={() => setPicking(null)}
          onInstalled={async () => {
            await onInstalled();
            setPicking(null);
          }}
        />
      )}
    </div>
  );
}

function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

/* -------------------------------------------------------------------- logs */

function LogsTab({ profileId, running }: { profileId: string; running: boolean }) {
  const toast = useLauncher((s) => s.toast);
  const [text, setText] = useState("");
  const [autoScroll, setAutoScroll] = useState(true);
  const bottomRef = useRef<HTMLDivElement | null>(null);

  const load = useCallback(async () => {
    try {
      setText(await api.readLog(profileId));
    } catch (error) {
      setText(String(error));
    }
  }, [profileId]);

  useEffect(() => {
    void load();
  }, [load]);

  useEffect(() => {
    if (!running) return;
    const timer = window.setInterval(() => void load(), 1500);
    return () => window.clearInterval(timer);
  }, [load, running]);

  useEffect(() => {
    if (autoScroll) bottomRef.current?.scrollIntoView({ block: "end" });
  }, [text, autoScroll]);

  return (
    <div className="flex h-full min-h-[420px] flex-col">
      <div className="mb-2 flex items-center justify-between">
        <p className="text-[11.5px] text-dim">
          Last 400 lines of the newest log file{autoScroll ? " · following" : ""}
        </p>
        <div className="flex items-center gap-2">
          <Toggle checked={autoScroll} onChange={setAutoScroll} label="Follow" />
          <Button variant="secondary" className="!h-8 !text-[11.5px]" onClick={() => void load()}>
            <RefreshCw size={12} /> Refresh
          </Button>
          <Button
            variant="primary"
            className="!h-8 !text-[11.5px]"
            onClick={() =>
              void api
                .openLogWindow(profileId)
                .catch((error) => toast(String(error), "error"))
            }
          >
            <ExternalLink size={12} /> Open in window
          </Button>
        </div>
      </div>
      <pre className="min-h-0 flex-1 overflow-auto rounded-lg border border-[#22242D] bg-[#0A0B0F] p-3 font-mono text-[10.5px] leading-relaxed text-[#B9C4C9]">
        {text || "No log yet. Launch the profile and the log will appear here."}
        <div ref={bottomRef} />
      </pre>
    </div>
  );
}

/* ---------------------------------------------------------------- settings */

function SettingsTab({
  draft,
  setDraft,
  saveDraft,
  sysMem,
  loaders,
  onOpenIcon,
  onOpenPresets,
  onDelete,
  onCheckCompatibility,
  onUnignore,
}: {
  draft: Profile;
  setDraft: (profile: Profile) => void;
  saveDraft: () => Promise<void>;
  sysMem: { maxMb: number; totalMb: number; recommendedMb: number } | null;
  loaders: string[];
  onOpenIcon: () => void;
  onOpenPresets: () => void;
  onDelete: () => void;
  onCheckCompatibility: () => void;
  onUnignore: () => void;
}) {
  return (
    <div className="grid gap-3 xl:grid-cols-2">
      <Card className="p-4">
        <h3 className="mb-3 text-[11px] font-medium uppercase tracking-[0.1em] text-muted">
          Instance
        </h3>
        <div className="space-y-3">
          <Field label="Name">
            <input
              className="input"
              value={draft.name}
              onChange={(event) => setDraft({ ...draft, name: event.target.value })}
              onBlur={() => void saveDraft()}
            />
          </Field>
          <div className="grid grid-cols-2 gap-3">
            <Field label="Loader">
              <Select
                value={draft.loader}
                options={[
                  { value: "weave", label: "Weave" },
                  { value: "fabric", label: "Fabric" },
                  { value: "neoforge", label: "NeoForge" },
                  { value: "vanilla", label: "Vanilla" },
                ]}
                onChange={(value) =>
                  setDraft({
                    ...draft,
                    loader: value,
                    loaderVersion: null,
                    ...(value === "weave" ? { minecraft: "1.21.1" } : {}),
                  })
                }
              />
            </Field>
            <Field label="Minecraft">
              <Select
                value={draft.minecraft}
                options={(draft.loader === "weave" ? WEAVE_VERSIONS : VERSIONS).map(
                  (version) => ({ value: version, label: version }),
                )}
                onChange={(value) => setDraft({ ...draft, minecraft: value, loaderVersion: null })}
              />
            </Field>
          </div>
          <Field
            label="Loader version"
            hint={
              draft.loader === "vanilla"
                ? "Vanilla has no loader version"
                : loaders.length === 0
                  ? draft.loader === "fabric"
                    ? "Loading Fabric builds…"
                    : "Latest build is picked automatically"
                  : undefined
            }
          >
            <Select
              value={draft.loaderVersion ?? ""}
              options={[
                { value: "", label: "Latest (auto)" },
                ...loaders.map((version) => ({ value: version, label: version })),
              ]}
              onChange={(value) => setDraft({ ...draft, loaderVersion: value || null })}
              disabled={draft.loader === "vanilla"}
            />
          </Field>
          <Field
            label="Instance folder"
            hint={draft.folder ? `instances/${draft.folder}` : "Named after this profile"}
          >
            <div className="flex gap-2">
              <input className="input font-mono text-[11px]" readOnly value={draft.folder} />
              <Button
                variant="secondary"
                className="!h-9 !px-2.5"
                onClick={() =>
                  void api
                    .openInstanceFolder(draft.id, "instance")
                    .catch((error) => useLauncher.getState().toast(String(error), "error"))
                }
                title="Open instance folder"
              >
                <FolderOpen size={13} />
              </Button>
            </div>
          </Field>
          <Field
            label="Memory"
            hint={sysMem ? `System has ${(sysMem.totalMb / 1024).toFixed(1)} GB · cap ${sysMem.maxMb} MB` : undefined}
          >
            <Slider
              value={draft.memoryMb}
              onChange={(value) => setDraft({ ...draft, memoryMb: value })}
              min={1024}
              max={sysMem?.maxMb ?? 16384}
              step={512}
              format={(value) => (value >= 1024 ? `${(value / 1024).toFixed(1)} GB` : `${value} MB`)}
            />
          </Field>
          <div className="flex items-center justify-between border-t border-[#22232C] pt-3">
            <button onClick={onOpenPresets} className="text-[11px] text-accent hover:opacity-80">
              Apply a preset
            </button>
            <Button variant="primary" className="!py-1.5 !text-[12px]" onClick={() => void saveDraft()}>
              Save
            </Button>
          </div>
        </div>
      </Card>

      <div className="space-y-3">
        <Card className="p-4">
          <div className="mb-2 flex items-center gap-2">
            <ShieldCheck size={13} className="text-accent" />
            <h3 className="text-[11px] font-medium uppercase tracking-[0.1em] text-muted">
              Compatibility
            </h3>
            {draft.ignoredPreflightErrors > 0 && <Badge tone="gold">ignored at launch</Badge>}
          </div>
          <p className="mb-3 text-[11.5px] leading-relaxed text-dim">
            Jars are checked before every launch, but the game is never stopped by the
            result. Open the report to install missing dependencies or fix conflicts;
            ignore it to keep the launch quiet until the error count changes.
          </p>
          {draft.loader !== "vanilla" && (
            <div className="mt-1 border-t border-[#22232C] pt-3">
              <PreflightPanel
                profile={draft}
                onUnignore={onUnignore}
                onOpenFull={onCheckCompatibility}
              />
            </div>
          )}
        </Card>

        <Card className="p-4">
          <h3 className="mb-3 text-[11px] font-medium uppercase tracking-[0.1em] text-muted">
            Appearance
          </h3>
          <div className="flex items-center gap-3">
            <ProfileIcon icon={draft.icon} loader={draft.loader} size={46} />
            <div className="flex-1">
              <p className="text-[12.5px] text-ink">Profile icon</p>
              <p className="text-[11px] text-dim">Shown on the profile card and this header.</p>
            </div>
            <Button variant="secondary" className="!h-8 !text-[11.5px]" onClick={onOpenIcon}>
              Change
            </Button>
          </div>
        </Card>

        <SnapshotsCard profileId={draft.id} />

        <Card className="p-4">
          <h3 className="text-[11px] font-medium uppercase tracking-[0.1em] text-muted">
            Danger zone
          </h3>
          <p className="mt-2 text-[11.5px] leading-relaxed text-dim">
            Deleting removes the profile and its whole instance folder, including worlds.
          </p>
          <button
            onClick={onDelete}
            className="mt-2 flex items-center gap-1.5 text-[11.5px] text-[#FF8F88] transition-opacity hover:opacity-80"
          >
            <Trash2 size={12} /> Delete this profile
          </button>
        </Card>
      </div>
    </div>
  );
}

function snapshotChanges(snapshot: ProfileSnapshot, current: ProfileMod[]): string {
  const before = new Map(snapshot.mods.map((mod) => [mod.id, mod]));
  const after = new Map(current.map((mod) => [mod.id, mod]));
  const added = current.filter((mod) => !before.has(mod.id));
  const removed = snapshot.mods.filter((mod) => !after.has(mod.id));
  const changed = current.filter((mod) => {
    const old = before.get(mod.id);
    return (
      old &&
      (old.versionId !== mod.versionId ||
        old.fileName !== mod.fileName ||
        old.enabled !== mod.enabled)
    );
  });
  const parts: string[] = [];
  for (const mod of added.slice(0, 3)) parts.push(`+ ${mod.name}`);
  if (added.length > 3) parts.push(`+${added.length - 3} more`);
  for (const mod of removed.slice(0, 3)) parts.push(`− ${mod.name}`);
  if (removed.length > 3) parts.push(`−${removed.length - 3} more`);
  for (const mod of changed.slice(0, 3)) {
    const old = before.get(mod.id)!;
    if (old.enabled !== mod.enabled) {
      parts.push(`${mod.enabled ? "Enabled" : "Disabled"} ${mod.name}`);
    } else if (old.version !== mod.version) {
      parts.push(`${mod.name} ${old.version ?? "?"} → ${mod.version ?? "?"}`);
    } else {
      parts.push(`Changed ${mod.name}`);
    }
  }
  if (changed.length > 3) parts.push(`${changed.length - 3} more changed`);
  return parts.length ? parts.join(" · ") : "No changes since this snapshot";
}

function SnapshotsCard({ profileId }: { profileId: string }) {
  const toast = useLauncher((s) => s.toast);
  const refresh = useLauncher((s) => s.refresh);
  const profiles = useLauncher((s) => s.profiles);
  const profile = profiles.find((item) => item.id === profileId);
  const [snapshots, setSnapshots] = useState<ProfileSnapshot[]>([]);
  const [loading, setLoading] = useState(true);
  const [restoring, setRestoring] = useState<string | null>(null);
  const [confirming, setConfirming] = useState<string | null>(null);

  const load = useCallback(async () => {
    setLoading(true);
    try {
      setSnapshots(await api.profileSnapshots(profileId));
    } catch (error) {
      toast(String(error), "error");
    } finally {
      setLoading(false);
    }
  }, [profileId, toast]);

  useEffect(() => {
    void load();
  }, [load]);

  async function restore(snapshot: ProfileSnapshot) {
    setRestoring(snapshot.id);
    try {
      await api.rollbackSnapshot(profileId, snapshot.id);
      await refresh();
      await load();
      setConfirming(null);
      toast("Profile restored to snapshot", "success");
    } catch (error) {
      toast(String(error), "error");
    } finally {
      setRestoring(null);
    }
  }

  return (
    <Card className="p-4">
      <div className="mb-2 flex items-center gap-2">
        <History size={13} className="text-accent" />
        <h3 className="text-[11px] font-medium uppercase tracking-[0.1em] text-muted">
          Snapshots
        </h3>
        <span className="ml-auto text-[10px] text-dim">last 10</span>
      </div>
      <p className="mb-2 text-[11px] leading-relaxed text-dim">
        Taken automatically before a mod is added, removed, updated or downgraded.
      </p>
      {loading ? (
        <div className="flex justify-center py-3">
          <Spinner size={14} />
        </div>
      ) : snapshots.length === 0 ? (
        <p className="rounded-md border border-dashed border-[#2A2C36] px-3 py-3 text-center text-[11px] text-dim">
          No snapshots yet. Change a mod and one will appear here.
        </p>
      ) : (
        <div className="max-h-[260px] space-y-1 overflow-y-auto">
          {snapshots.map((snapshot, index) => {
            // A snapshot is taken immediately before a change, so compare it
            // with the next newer snapshot (or the live profile for the newest).
            const after = index === 0 ? profile?.mods : snapshots[index - 1].mods;
            return (
            <div key={snapshot.id} className="rounded-md border border-transparent px-2 py-1.5 hover:bg-[#14151C]">
              <div className="flex items-center gap-2">
                <div className="min-w-0 flex-1">
                  <p className="truncate text-[11.5px] text-soft">{snapshot.reason}</p>
                  <p className="text-[10px] text-dim">
                    {new Date(snapshot.created).toLocaleString()}
                  </p>
                  <p className="mt-0.5 line-clamp-2 text-[10px] leading-relaxed text-[#A9B4B9]">
                    {after ? snapshotChanges(snapshot, after) : `${snapshot.mods.length} mods`}
                  </p>
                </div>
                {confirming === snapshot.id ? (
                  <div className="flex flex-none gap-1">
                    <Button
                      variant="danger"
                      className="!h-6 !px-2 !text-[10px]"
                      loading={restoring === snapshot.id}
                      onClick={() => void restore(snapshot)}
                    >
                      Confirm
                    </Button>
                    <Button
                      variant="ghost"
                      className="!h-6 !px-1.5 !text-[10px]"
                      onClick={() => setConfirming(null)}
                    >
                      No
                    </Button>
                  </div>
                ) : (
                  <Button
                    variant="secondary"
                    className="!h-6 flex-none !px-2 !text-[10px]"
                    onClick={() => setConfirming(snapshot.id)}
                  >
                    <RotateCcw size={10} /> Restore
                  </Button>
                )}
              </div>
            </div>
            );
          })}
        </div>
      )}
    </Card>
  );
}

/* ------------------------------------------------------------------ export */

const FORMATS = [
  { value: "weavepack", label: "Weave pack", ext: "weave", note: "Mods bundled, works offline" },
  { value: "noriskpack", label: "NoRisk pack", ext: "noriskpack", note: "profile.json + overrides" },
  { value: "modrinth", label: "Modrinth .mrpack", ext: "mrpack", note: "For Modrinth / other launchers" },
  { value: "curseforge", label: "CurseForge zip", ext: "zip", note: "Importable into the CF app" },
];

function ExportModal({ profile, onClose }: { profile: Profile; onClose: () => void }) {
  const toast = useLauncher((s) => s.toast);
  const [format, setFormat] = useState("weavepack");
  const [includeConfigs, setIncludeConfigs] = useState(true);
  const [busy, setBusy] = useState(false);

  const chosen = useMemo(
    () => FORMATS.find((item) => item.value === format) ?? FORMATS[0],
    [format],
  );

  async function run() {
    const path = await save({
      defaultPath: `${profile.name.replace(/[^\w\-]+/g, "-")}.${chosen.ext}`,
      filters: [{ name: chosen.label, extensions: [chosen.ext] }],
    });
    if (!path) return;
    setBusy(true);
    try {
      await api.exportPack(profile.id, format, path, includeConfigs);
      toast(`Exported to ${path}`, "success");
      onClose();
    } catch (error) {
      toast(String(error), "error");
    } finally {
      setBusy(false);
    }
  }

  return (
    <Modal open onClose={onClose} title={`Export ${profile.name}`} width={560}>
      <div className="space-y-2">
        {FORMATS.map((item) => (
          <button
            key={item.value}
            onClick={() => setFormat(item.value)}
            className={
              format === item.value
                ? "flex w-full items-center gap-3 rounded-lg border border-accent/60 bg-[#10222B] px-3 py-2.5 text-left"
                : "flex w-full items-center gap-3 rounded-lg border border-[#24262F] bg-[#14151B] px-3 py-2.5 text-left transition-colors hover:border-[#33363F]"
            }
          >
            <FileArchive
              size={16}
              className={format === item.value ? "text-accent" : "text-dim"}
            />
            <span className="min-w-0 flex-1">
              <span className="block text-[13px] text-ink">
                {item.label} <span className="text-dim">.{item.ext}</span>
              </span>
              <span className="block text-[11px] text-dim">{item.note}</span>
            </span>
          </button>
        ))}
      </div>

      <label className="mt-4 flex items-center gap-2.5 rounded-lg border border-[#24262F] bg-[#14151B] px-3 py-2.5">
        <input
          type="checkbox"
          checked={includeConfigs}
          onChange={(event) => setIncludeConfigs(event.target.checked)}
          className="h-3.5 w-3.5 accent-[var(--accent)]"
        />
        <span className="text-[12px] text-soft">
          Include config, resource packs and shaders
        </span>
      </label>

      <div className="mt-4 flex justify-end gap-2">
        <Button variant="ghost" onClick={onClose}>
          Cancel
        </Button>
        <Button variant="primary" loading={busy} onClick={() => void run()}>
          Export
        </Button>
      </div>
    </Modal>
  );
}

function PresetPickerModal({
  profile,
  onClose,
  onApplied,
  onManage,
}: {
  profile: Profile;
  onClose: () => void;
  onApplied: () => Promise<void>;
  onManage: () => void;
}) {
  const presets = useLauncher((s) => s.presets);
  const toast = useLauncher((s) => s.toast);
  const [applying, setApplying] = useState<string | null>(null);

  async function apply(presetId: string) {
    setApplying(presetId);
    try {
      await api.applyPreset(profile.id, presetId);
      await onApplied();
      toast("Preset applied", "success");
    } catch (error) {
      toast(String(error), "error");
    } finally {
      setApplying(null);
    }
  }

  return (
    <Modal open onClose={onClose} title="Apply a preset" width={620}>
      <p className="mb-3 rounded-lg border border-[#3A3320] bg-[#221D10] px-3 py-2 text-[11.5px] leading-relaxed text-gold">
        Applying a preset replaces this profile&#39;s mod list, loader and Minecraft version.
      </p>
      <div className="max-h-[420px] space-y-1.5 overflow-y-auto">
        {presets.map((preset) => {
          const active = preset.id === profile.presetId;
          return (
            <div
              key={preset.id}
              className="flex items-center gap-3 rounded-lg border border-[#24262F] bg-[#14151B] px-3 py-2.5"
            >
              <div className="min-w-0 flex-1">
                <div className="flex items-center gap-2">
                  <p className="truncate text-[12.5px] text-ink">{preset.name}</p>
                  {active && <Badge tone="accent">current</Badge>}
                </div>
                <p className="text-[10.5px] text-dim">
                  {preset.loader} · {preset.minecraft} · {preset.mods.length} mods
                </p>
              </div>
              <Button
                variant={active ? "secondary" : "primary"}
                className="!h-7 !px-2 !text-[11px]"
                loading={applying === preset.id}
                onClick={() => void apply(preset.id)}
              >
                Apply
              </Button>
            </div>
          );
        })}
        {presets.length === 0 && (
          <p className="py-6 text-center text-[12px] text-dim">No presets installed.</p>
        )}
      </div>
      <div className="mt-3 flex justify-end gap-2">
        <Button variant="ghost" onClick={onManage}>
          Manage presets
        </Button>
        <Button variant="secondary" onClick={onClose}>
          Done
        </Button>
      </div>
    </Modal>
  );
}
