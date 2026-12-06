import { open } from "@tauri-apps/plugin-dialog";
import {
  Clock,
  Copy,
  FolderOpen,
  FolderInput,
  LayoutGrid,
  Layers,
  List,
  Package,
  Pin,
  PinOff,
  Play,
  Plus,
  Search,
  Settings2,
  Square,
  Trash2,
  TriangleAlert,
} from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import { api } from "../api";
import { ProfileIcon } from "../components/ProfileIcon";
import { Select } from "../components/Select";
import { Slider } from "../components/Slider";
import { Badge, Button, Card, EmptyState, Field, Modal, Spinner } from "../components/ui";
import { usePresence } from "../lib/presence";
import { loaderName } from "../lib/profileLabel";
import { formatPlaytime, relativeTime, useLauncher } from "../store";
import type { Profile, SystemMemory } from "../types";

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

const WEAVE_VERSIONS = ["1.21.1"];

const LOADERS = [
  { value: "weave", label: "Weave" },
  { value: "fabric", label: "Fabric" },
  { value: "neoforge", label: "NeoForge" },
  { value: "vanilla", label: "Vanilla" },
];

type LayoutMode = "list" | "grid" | "compact";
type SortMode = "lastPlayed" | "name" | "created" | "version";

const GROUPS = [
  { id: "all", label: "All" },
  { id: "weave", label: "Weave" },
  { id: "fabric", label: "Fabric" },
  { id: "neoforge", label: "NeoForge" },
  { id: "vanilla", label: "Vanilla" },
];

export function ProfilesPage({
  onOpenProfile,
}: {
  onOpenProfile: (id: string) => void;
}) {
  const profiles = useLauncher((s) => s.profiles);
  const presets = useLauncher((s) => s.presets);
  const refresh = useLauncher((s) => s.refresh);
  const toast = useLauncher((s) => s.toast);
  const activeId = useLauncher((s) => s.activeProfile);
  const crashedProfiles = useLauncher((s) => s.crashedProfiles);
  const clearCrashed = useLauncher((s) => s.clearCrashed);

  const [creating, setCreating] = useState(false);
  const [name, setName] = useState("");
  const [presetId, setPresetId] = useState<string | null>(null);
  const [loader, setLoader] = useState("fabric");
  const [minecraft, setMinecraft] = useState("1.21.1");
  const [memory, setMemory] = useState(4096);
  const [sysMem, setSysMem] = useState<SystemMemory | null>(null);
  const [busy, setBusy] = useState(false);

  const [group, setGroup] = useState("all");
  const [query, setQuery] = useState("");
  const [sort, setSort] = useState<SortMode>("lastPlayed");
  const [layout, setLayout] = useState<LayoutMode>("grid");
  const [menuFor, setMenuFor] = useState<string | null>(null);
  const [confirmDelete, setConfirmDelete] = useState<Profile | null>(null);
  const [launching, setLaunching] = useState<string | null>(null);
  const [importing, setImporting] = useState(false);

  useEffect(() => {
    void api.systemMemory().then((info) => {
      setSysMem(info);
      setMemory((current) => (current > info.maxMb ? info.recommendedMb : current));
    });
  }, []);

  useEffect(() => {
    if (!menuFor) return;
    const close = () => setMenuFor(null);
    window.addEventListener("mousedown", close);
    return () => window.removeEventListener("mousedown", close);
  }, [menuFor]);

  const preset = presets.find((item) => item.id === presetId) ?? null;

  usePresence(
    "Creating a profile",
    preset ? `From ${preset.name}` : `${loaderName(loader)} ${minecraft}`,
    creating,
  );
  usePresence("Importing a modpack", "Reading the pack and its mods", importing);

  useEffect(() => {
    if (!preset) return;
    setLoader(preset.loader);
    setMinecraft(preset.minecraft);
    if (!name.trim()) setName(preset.name);
  }, [preset]);

  async function create() {
    setBusy(true);
    try {
      const profile = await api.createProfile({
        name: name.trim() || "New profile",
        loader,
        minecraft,
        presetId: presetId ?? undefined,
        memoryMb: memory,
      });
      await refresh();
      setCreating(false);
      setName("");
      setPresetId(null);
      toast(`${profile.name} created`, "success");
      onOpenProfile(profile.id);
    } catch (error) {
      toast(String(error), "error");
    } finally {
      setBusy(false);
    }
  }

  async function importPack() {
    const picked = await open({
      multiple: false,
      filters: [
        {
          name: "Modpack",
          extensions: ["weave", "zip", "mrpack", "noriskpack", "weavepack", "json"],
        },
      ],
    });
    if (typeof picked !== "string") return;
    setImporting(true);
    try {
      const profile = await api.importPack(picked);
      await refresh();
      toast(`Imported ${profile.name}`, "success");
      onOpenProfile(profile.id);
    } catch (error) {
      toast(String(error), "error");
    } finally {
      setImporting(false);
    }
  }

  async function togglePin(profile: Profile) {
    try {
      await api.saveProfile({ ...profile, pinned: !profile.pinned });
      await refresh();
    } catch (error) {
      toast(String(error), "error");
    }
  }

  async function launch(profile: Profile) {
    if (profile.running) {
      await api.stopProfile(profile.id);
      await refresh();
      return;
    }
    setLaunching(profile.id);
    try {
      await api.launchProfile(profile.id);
      // Keep the badge when preparation fails and nothing was launched.
      clearCrashed(profile.id);
      await refresh();
    } catch (error) {
      toast(String(error), "error");
    } finally {
      setLaunching(null);
    }
  }

  const counts = useMemo(() => {
    const map: Record<string, number> = { all: profiles.length };
    for (const profile of profiles) {
      map[profile.loader] = (map[profile.loader] ?? 0) + 1;
    }
    return map;
  }, [profiles]);

  const visible = useMemo(() => {
    const needle = query.trim().toLowerCase();
    const filtered = profiles.filter((profile) => {
      if (group !== "all" && profile.loader !== group) return false;
      if (!needle) return true;
      return (
        profile.name.toLowerCase().includes(needle) ||
        profile.minecraft.toLowerCase().includes(needle) ||
        profile.loader.toLowerCase().includes(needle)
      );
    });
    return [...filtered].sort((a, b) => {
      if (a.pinned !== b.pinned) return a.pinned ? -1 : 1;
      switch (sort) {
        case "name":
          return a.name.localeCompare(b.name);
        case "created":
          return b.created - a.created;
        case "version":
          return b.minecraft.localeCompare(a.minecraft, undefined, { numeric: true });
        default:
          return (b.lastPlayed ?? 0) - (a.lastPlayed ?? 0);
      }
    });
  }, [profiles, group, query, sort]);

  const columns =
    layout === "compact"
      ? "grid-cols-1 lg:grid-cols-3"
      : layout === "grid"
        ? "grid-cols-1 xl:grid-cols-2"
        : "grid-cols-1";

  return (
    <div className="flex h-full flex-col overflow-hidden">
      <div className="flex flex-none items-center gap-1 border-b border-[#1C1D24] px-6 pt-3">
        {GROUPS.map((entry) => (
          <button
            key={entry.id}
            onClick={() => setGroup(entry.id)}
            className={
              group === entry.id
                ? "relative px-3.5 pb-2.5 pt-1 text-[12px] font-medium text-ink"
                : "relative px-3.5 pb-2.5 pt-1 text-[12px] text-dim transition-colors hover:text-soft"
            }
          >
            <span className="flex items-center gap-2">
              {entry.label}
              <span className="rounded bg-[#1E2029] px-1.5 py-0.5 text-[10px] text-muted">
                {counts[entry.id] ?? 0}
              </span>
            </span>
            {group === entry.id && (
              <span className="absolute inset-x-2 bottom-0 h-[2px] rounded-full bg-accent" />
            )}
          </button>
        ))}
      </div>

      <div className="flex flex-none flex-wrap items-center gap-2 border-b border-[#1C1D24] px-6 py-3">
        <div className="relative min-w-[220px] flex-1">
          <Search
            size={14}
            className="pointer-events-none absolute left-3 top-1/2 -translate-y-1/2 text-dim"
          />
          <input
            className="input h-9 pl-8"
            placeholder="Search profiles"
            value={query}
            onChange={(event) => setQuery(event.target.value)}
          />
        </div>

        <Select
          value={sort}
          options={[
            { value: "lastPlayed", label: "Last played" },
            { value: "name", label: "Name" },
            { value: "created", label: "Newest" },
            { value: "version", label: "Game version" },
          ]}
          onChange={(value) => setSort(value as SortMode)}
          className="w-[150px] flex-none"
        />

        <div className="flex items-center gap-1 rounded-lg border border-[#24262F] bg-[#13141A] p-0.5">
          {(
            [
              { id: "list", icon: List, label: "List" },
              { id: "grid", icon: LayoutGrid, label: "Grid" },
              { id: "compact", icon: LayoutGrid, label: "Compact" },
            ] as const
          ).map(({ id, icon: Icon, label }) => (
            <button
              key={id}
              title={label}
              onClick={() => setLayout(id)}
              className={
                layout === id
                  ? "rounded-md bg-[#22242D] p-1.5 text-ink"
                  : "rounded-md p-1.5 text-dim transition-colors hover:text-soft"
              }
            >
              <Icon size={15} className={id === "compact" ? "scale-90" : undefined} />
            </button>
          ))}
        </div>

        <div className="ml-auto flex items-center gap-2">
          <Button variant="secondary" disabled={importing} onClick={() => void importPack()}>
            {importing ? <Spinner size={14} /> : <FolderInput size={14} />}
            {importing ? "Importing…" : "Import"}
          </Button>
          <Button variant="primary" onClick={() => setCreating(true)}>
            <Plus size={14} /> New profile
          </Button>
        </div>
      </div>

      <div className="min-h-0 flex-1 overflow-y-auto px-6 py-4">
        {profiles.length === 0 ? (
          <EmptyState
            icon={<Layers size={22} />}
            title="No profiles yet"
            body="Start from one of the built-in presets or create an empty profile and add your own mods."
            action={
              <Button variant="primary" onClick={() => setCreating(true)}>
                <Plus size={14} /> New profile
              </Button>
            }
          />
        ) : visible.length === 0 ? (
          <EmptyState
            icon={<Search size={22} />}
            title="No profiles match"
            body="Try another group or clear the search."
          />
        ) : (
          <div className={`grid gap-2.5 ${columns}`}>
            {visible.map((profile) => {
              const mods = profile.mods.filter((mod) => mod.enabled).length;
              const isMenu = menuFor === profile.id;
              return (
                <Card key={profile.id} className="group relative p-3">
                  <div className="flex items-start gap-3">
                    <button onClick={() => onOpenProfile(profile.id)} className="flex-none">
                      <ProfileIcon icon={profile.icon} loader={profile.loader} size={52} />
                    </button>
                    <button
                      onClick={() => onOpenProfile(profile.id)}
                      className="min-w-0 flex-1 text-left"
                    >
                      <div className="flex min-w-0 items-center gap-2">
                        <h3 className="truncate text-[13.5px] font-medium text-ink">
                          {profile.name}
                        </h3>
                        {crashedProfiles[profile.id] !== undefined ? (
                          <Badge tone="bad">crashed</Badge>
                        ) : (
                          profile.id === activeId && <Badge tone="accent">active</Badge>
                        )}
                        {profile.running && <Badge tone="good">running</Badge>}
                      </div>
                      <div className="mt-1 flex items-center gap-1.5 text-[10.5px] text-dim">
                        <span className="chip !rounded !px-1.5 !py-0.5 !text-[9.5px] uppercase">
                          {profile.loader}
                        </span>
                        <span>{profile.minecraft}</span>
                        <span className="text-[#33363F]">•</span>
                        <span className="flex items-center gap-1">
                          <Package size={10} /> {mods}
                        </span>
                        <span className="text-[#33363F]">•</span>
                        <span className="flex items-center gap-1">
                          <Clock size={10} /> {formatPlaytime(profile.playtimeSeconds)}
                        </span>
                      </div>
                      <p className="mt-0.5 truncate text-[10.5px] text-dim">
                        {relativeTime(profile.lastPlayed)}
                        {" · "}
                        {profile.memoryMb} MB
                      </p>
                    </button>

                    <div className="flex flex-none items-center gap-0.5">
                      <button
                        title={profile.pinned ? "Unpin" : "Pin to top"}
                        onClick={(event) => {
                          event.stopPropagation();
                          void togglePin(profile);
                        }}
                        className={
                          profile.pinned
                            ? "rounded-md p-1.5 text-gold hover:bg-[#2E2411]"
                            : "rounded-md p-1.5 text-dim opacity-0 transition-opacity hover:bg-[#22242D] hover:text-soft group-hover:opacity-100"
                        }
                      >
                        {profile.pinned ? <PinOff size={13} /> : <Pin size={13} />}
                      </button>
                      <button
                        title="Profile options"
                        onClick={(event) => {
                          event.stopPropagation();
                          setMenuFor(isMenu ? null : profile.id);
                        }}
                        className="rounded-md p-1.5 text-dim transition-colors hover:bg-[#22242D] hover:text-soft"
                      >
                        <Settings2 size={14} />
                      </button>
                    </div>
                  </div>

                  <div className="mt-3 flex items-center gap-1.5 border-t border-[#22232C] pt-2.5">
                    <Button
                      variant="primary"
                      className="!h-7 flex-1 !px-2 !text-[11px]"
                      loading={launching === profile.id}
                      onClick={() => void launch(profile)}
                    >
                      {profile.running ? (
                        <>
                          <Square size={11} /> Stop
                        </>
                      ) : (
                        <>
                          <Play size={11} fill="currentColor" /> Play
                        </>
                      )}
                    </Button>
                    <Button
                      variant="secondary"
                      className="!h-7 !px-2 !text-[11px]"
                      onClick={() => onOpenProfile(profile.id)}
                    >
                      <Package size={11} /> Mods
                    </Button>
                    <Button
                      variant="secondary"
                      className="!h-7 !px-2 !text-[11px]"
                      title="Open the instance folder"
                      onClick={() =>
                        void api
                          .openInstanceFolder(profile.id, "instance")
                          .catch((error) => toast(String(error), "error"))
                      }
                    >
                      <FolderOpen size={12} />
                    </Button>
                  </div>

                  {isMenu && (
                    <div
                      className="animate-pop absolute right-2 top-11 z-30 w-[180px] overflow-hidden rounded-lg border border-[#2F313B] bg-[#14151B] p-1 shadow-2xl"
                      onMouseDown={(event) => event.stopPropagation()}
                    >
                      <MenuItem
                        icon={<FolderOpen size={13} />}
                        label="Open folder"
                        onClick={() => {
                          setMenuFor(null);
                          void api
                            .openInstanceFolder(profile.id, "instance")
                            .catch((error) => toast(String(error), "error"));
                        }}
                      />
                      <MenuItem
                        icon={<Copy size={13} />}
                        label="Duplicate"
                        onClick={async () => {
                          setMenuFor(null);
                          try {
                            await api.duplicateProfile(profile.id);
                            await refresh();
                            toast("Profile duplicated", "success");
                          } catch (error) {
                            toast(String(error), "error");
                          }
                        }}
                      />
                      <MenuItem
                        icon={<Settings2 size={13} />}
                        label="Settings & mods"
                        onClick={() => {
                          setMenuFor(null);
                          onOpenProfile(profile.id);
                        }}
                      />
                      <div className="my-1 h-px bg-[#24262F]" />
                      <MenuItem
                        icon={<Trash2 size={13} />}
                        label="Delete profile"
                        destructive
                        onClick={() => {
                          setMenuFor(null);
                          setConfirmDelete(profile);
                        }}
                      />
                    </div>
                  )}
                </Card>
              );
            })}
          </div>
        )}
      </div>

      <Modal open={creating} onClose={() => setCreating(false)} title="New profile" width={540}>
        <div className="space-y-4">
          <Field label="Name">
            <input
              className="input"
              autoFocus
              placeholder="e.g. Survival"
              value={name}
              onChange={(event) => setName(event.target.value)}
            />
          </Field>

          <Field
            label="Start from a preset"
            hint="A preset sets the loader, Minecraft version and every mod."
          >
            <Select
              value={presetId}
              options={[
                { value: "", label: "Empty profile — I'll add my own mods" },
                ...presets.map((item) => ({
                  value: item.id,
                  label: item.name,
                  hint: `${item.loader} · ${item.minecraft} · ${item.mods.length} mods`,
                })),
              ]}
              onChange={(value) => setPresetId(value || null)}
            />
          </Field>

          <div className="grid grid-cols-2 gap-3">
            <Field
              label="Loader"
              hint={loader === "vanilla" ? "The plain game — no loader, no mods." : undefined}
            >
              <Select
                value={loader}
                options={LOADERS}
                onChange={(value) => {
                  setLoader(value);
                  if (value === "weave") setMinecraft("1.21.1");
                }}
                disabled={Boolean(preset)}
              />
            </Field>
            <Field label="Minecraft version">
              <Select
                value={minecraft}
                options={(preset?.loader === "weave" || loader === "weave"
                  ? WEAVE_VERSIONS
                  : VERSIONS
                ).map((version) => ({ value: version, label: version }))}
                onChange={setMinecraft}
                disabled={Boolean(preset)}
              />
            </Field>
          </div>

          <Field
            label="Memory"
            hint={
              sysMem
                ? `This machine has ${(sysMem.totalMb / 1024).toFixed(1)} GB. ${sysMem.recommendedMb} MB is a good default; the cap keeps 2 GB for the OS.`
                : "Detecting your memory…"
            }
          >
            <Slider
              value={memory}
              onChange={setMemory}
              min={1024}
              max={sysMem?.maxMb ?? 16384}
              step={512}
              format={(value) => (value >= 1024 ? `${(value / 1024).toFixed(1)} GB` : `${value} MB`)}
            />
          </Field>

          <div className="flex justify-end gap-2 pt-1">
            <Button variant="ghost" onClick={() => setCreating(false)}>
              Cancel
            </Button>
            <Button variant="primary" loading={busy} onClick={() => void create()}>
              <Plus size={14} /> Create
            </Button>
          </div>
        </div>
      </Modal>

      <Modal
        open={confirmDelete !== null}
        onClose={() => setConfirmDelete(null)}
        title="Delete profile"
        width={420}
      >
        <div className="flex items-start gap-3">
          <span className="mt-0.5 flex h-9 w-9 flex-none items-center justify-center rounded-lg bg-[#2B1517] text-[#FF8F88]">
            <TriangleAlert size={17} />
          </span>
          <div className="min-w-0">
            <p className="text-[13px] text-ink">
              Delete <span className="font-medium">{confirmDelete?.name}</span>?
            </p>
            <p className="mt-1 text-[12px] leading-relaxed text-dim">
              Its instance folder, worlds and mods are removed from disk. This cannot be undone.
            </p>
          </div>
        </div>
        <div className="mt-4 flex justify-end gap-2">
          <Button variant="ghost" onClick={() => setConfirmDelete(null)}>
            Cancel
          </Button>
          <Button
            variant="danger"
            onClick={async () => {
              if (!confirmDelete) return;
              try {
                await api.deleteProfile(confirmDelete.id);
                await refresh();
                setConfirmDelete(null);
                toast("Profile deleted", "success");
              } catch (error) {
                toast(String(error), "error");
              }
            }}
          >
            <Trash2 size={13} /> Delete
          </Button>
        </div>
      </Modal>
    </div>
  );
}

function MenuItem({
  icon,
  label,
  onClick,
  destructive,
}: {
  icon: React.ReactNode;
  label: string;
  onClick: () => void;
  destructive?: boolean;
}) {
  return (
    <button
      onClick={onClick}
      className={
        destructive
          ? "flex w-full items-center gap-2 rounded-md px-2 py-1.5 text-left text-[12px] text-[#FF8F88] transition-colors hover:bg-[#2B1517]"
          : "flex w-full items-center gap-2 rounded-md px-2 py-1.5 text-left text-[12px] text-soft transition-colors hover:bg-[#22232C] hover:text-ink"
      }
    >
      {icon}
      {label}
    </button>
  );
}
