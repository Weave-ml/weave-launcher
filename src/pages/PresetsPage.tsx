import { open, save } from "@tauri-apps/plugin-dialog";
import {
  ChevronDown,
  Copy,
  Download,
  FileJson,
  Layers,
  Lock,
  Plus,
  Trash2,
} from "lucide-react";
import { useState } from "react";
import { api } from "../api";
import { PresetModPicker } from "../components/PresetModPicker";
import { Select } from "../components/Select";
import { Badge, Button, EmptyState, Field, Modal } from "../components/ui";
import { usePresence } from "../lib/presence";
import { useLauncher } from "../store";
import type { Preset } from "../types";

const MC_VERSIONS = [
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

/** Presets are nrc's sync packs: one collapsible row per pack, mods inside. */
export function PresetsPage({
  onOpenProfile,
}: {
  onOpenProfile: (id: string) => void;
}) {
  const presets = useLauncher((s) => s.presets);
  const profiles = useLauncher((s) => s.profiles);
  const refresh = useLauncher((s) => s.refresh);
  const toast = useLauncher((s) => s.toast);

  const [expanded, setExpanded] = useState<string | null>(null);
  const [target, setTarget] = useState<string | null>(profiles[0]?.id ?? null);
  const [comparing, setComparing] = useState(false);
  const [a, setA] = useState<string | null>(null);
  const [b, setB] = useState<string | null>(null);
  const [diff, setDiff] = useState<Array<{ name: string; slug: string | null; status: string; description?: string | null }>>([]);
  const [busy, setBusy] = useState<string | null>(null);
  const [picker, setPicker] = useState<Preset | null>(null);

  const builtin = presets.filter((preset) => preset.source === "seed");
  const mine = presets.filter((preset) => preset.source !== "seed");
  const openPreset = presets.find((preset) => preset.id === expanded) ?? null;

  usePresence(
    comparing ? "Comparing presets" : openPreset ? "Looking at a preset" : "Browsing presets",
    openPreset
      ? `${openPreset.name} · ${openPreset.mods.length} mods`
      : `${builtin.length} built-in · ${mine.length} yours`,
  );

  async function apply(preset: Preset) {
    if (!target) {
      toast("Create a profile first", "error");
      return;
    }
    setBusy(preset.id);
    try {
      await api.applyPreset(target, preset.id);
      await refresh();
      toast(`${preset.name} applied`, "success");
      onOpenProfile(target);
    } catch (error) {
      toast(String(error), "error");
    } finally {
      setBusy(null);
    }
  }

  async function duplicate(preset: Preset) {
    try {
      const copy = await api.copyPreset(preset.id);
      await refresh();
      setExpanded(copy.id);
      toast(`Copied to "${copy.name}" — now editable`, "success");
    } catch (error) {
      toast(String(error), "error");
    }
  }

  async function exportPreset(preset: Preset) {
    const path = await save({
      defaultPath: `${preset.name.replace(/[^\w\-]+/g, "-")}.json`,
      filters: [{ name: "Weave preset", extensions: ["json"] }],
    });
    if (!path) return;
    try {
      await api.exportPreset(preset.id, path);
      toast("Preset exported", "success");
    } catch (error) {
      toast(String(error), "error");
    }
  }

  async function importPreset() {
    const picked = await open({
      multiple: false,
      filters: [{ name: "Preset", extensions: ["json"] }],
    });
    if (typeof picked !== "string") return;
    try {
      const preset = await api.importPreset(picked);
      await refresh();
      toast(`Imported ${preset.name}`, "success");
    } catch (error) {
      toast(String(error), "error");
    }
  }

  async function remove(preset: Preset) {
    try {
      await api.deletePreset(preset.id);
      await refresh();
      toast("Preset deleted", "success");
    } catch (error) {
      toast(String(error), "error");
    }
  }

  async function patch(preset: Preset, changes: Partial<Preset>) {
    try {
      await api.savePreset({ ...preset, ...changes });
      await refresh();
    } catch (error) {
      toast(String(error), "error");
    }
  }

  async function dropMod(preset: Preset, name: string) {
    try {
      await api.removePresetMod(preset.id, name);
      await refresh();
      toast("Mod removed from the preset", "success");
    } catch (error) {
      toast(String(error), "error");
    }
  }

  // The mod browser replaces the list, like the profile's mods tab, instead of
  // borrowing a profile just to build a preset.
  if (picker) {
    return (
      <PresetModPicker
        preset={presets.find((preset) => preset.id === picker.id) ?? picker}
        onClose={() => setPicker(null)}
        onChanged={refresh}
      />
    );
  }

  return (
    <div className="flex h-full flex-col">
      <div className="flex h-11 flex-none items-center justify-between border-b border-[#1C1D24] px-5">
        <div className="flex items-center gap-2 text-[11px] uppercase tracking-[0.14em] text-muted">
          <Layers size={13} /> Presets
          <span className="text-[#33363F]">/</span>
          <span className="normal-case tracking-normal text-dim">
            {builtin.length} built-in · {mine.length} yours
          </span>
        </div>
        <div className="flex items-center gap-3">
          <Select
            value={target}
            options={profiles.map((profile) => ({
              value: profile.id,
              label: `Apply to: ${profile.name}`,
            }))}
            onChange={setTarget}
            placeholder="No profile"
            width={230}
            buttonClassName="h-7 !text-[11px]"
            align="right"
          />
          <button
            onClick={() => void importPreset()}
            className="text-[11px] uppercase tracking-wider text-dim transition-colors hover:text-ink"
          >
            Import
          </button>
          <button
            onClick={() => setComparing(true)}
            className="text-[11px] uppercase tracking-wider text-dim transition-colors hover:text-ink"
          >
            Compare
          </button>
          <button
            onClick={async () => {
              const preset = await api.savePreset({
                id: "",
                family: null,
                name: "New preset",
                loader: "fabric",
                minecraft: "1.21.1",
                description: "",
                mods: [],
                isLatestTarget: false,
                source: "user",
                updated: 0,
              });
              await refresh();
              setExpanded(preset.id);
            }}
            className="flex items-center gap-1 text-[11px] uppercase tracking-wider text-accent transition-opacity hover:opacity-80"
          >
            <Plus size={12} /> New
          </button>
        </div>
      </div>

      <div className="min-h-0 flex-1 overflow-y-auto p-4">
        <div className="mb-3 rounded-lg border border-[#22242D] bg-[#12131A] px-4 py-3">
          <p className="text-[12px] leading-relaxed text-soft">
            Built-in presets are read-only — they ship with the launcher and stay
            identical for everyone. Use <span className="text-accent">Duplicate</span>{" "}
            to get an editable copy you can share as a
            <span className="font-mono"> .json</span>.
          </p>
        </div>

        <div className="space-y-2">
          {presets.map((preset) => {
            const isOpen = expanded === preset.id;
            const locked = preset.source === "seed";
            return (
              <div
                key={preset.id}
                className="overflow-hidden rounded-lg border border-[#23252E] bg-[#12131A]"
              >
                <div
                  onClick={() => setExpanded(isOpen ? null : preset.id)}
                  className="group flex cursor-pointer items-center gap-3 px-4 py-3 transition-colors hover:bg-white/[0.02]"
                >
                  <span className="flex h-9 w-9 flex-none items-center justify-center rounded-lg bg-[#1B1D26] text-accent">
                    {locked ? <Lock size={15} /> : <Layers size={15} />}
                  </span>
                  <div className="min-w-0 flex-1">
                    <div className="flex items-center gap-2">
                      <h3 className="truncate text-[13px] font-medium text-ink">
                        {preset.name}
                      </h3>
                      <Badge tone={locked ? "default" : "accent"}>
                        {locked ? "built-in" : "yours"}
                      </Badge>
                    </div>
                    <p className="truncate text-[11px] text-dim">
                      {preset.loader} · {preset.minecraft} · {preset.mods.length} mods
                      {preset.description ? ` · ${preset.description}` : ""}
                    </p>
                  </div>

                  <div
                    className="flex items-center gap-1"
                    onClick={(event) => event.stopPropagation()}
                  >
                    <Button
                      variant="primary"
                      className="!px-2.5 !py-1 !text-[11px]"
                      loading={busy === preset.id}
                      onClick={() => void apply(preset)}
                    >
                      Apply
                    </Button>
                    {locked && (
                      <IconButton
                        title="Duplicate so it can be edited"
                        onClick={() => void duplicate(preset)}
                      >
                        <Copy size={13} />
                      </IconButton>
                    )}
                    <IconButton
                      title="Export as .json"
                      onClick={() => void exportPreset(preset)}
                    >
                      <FileJson size={13} />
                    </IconButton>
                    {!locked && (
                      <IconButton
                        title="Delete"
                        onClick={() => void remove(preset)}
                        danger
                      >
                        <Trash2 size={13} />
                      </IconButton>
                    )}
                  </div>

                  <ChevronDown
                    size={15}
                    className="flex-none text-dim transition-transform"
                    style={{ transform: isOpen ? "rotate(180deg)" : undefined }}
                  />
                </div>

                {isOpen && (
                  <div className="border-t border-[#21232B]">
                    {!locked && (
                      <div className="flex flex-wrap items-end gap-2 border-b border-[#1D1F27] bg-[#101117] px-3 py-2.5">
                        <Field label="Preset name" className="min-w-[170px] flex-1">
                          <input
                            key={`${preset.id}-name`}
                            className="input !h-8 !py-1 !text-[12px]"
                            defaultValue={preset.name}
                            onBlur={(event) => {
                              const name = event.target.value.trim();
                              if (name && name !== preset.name) void patch(preset, { name });
                            }}
                          />
                        </Field>
                        <Field label="Loader">
                          <Select
                            value={preset.loader}
                            options={[
                              { value: "weave", label: "Weave" },
                              { value: "fabric", label: "Fabric" },
                              { value: "neoforge", label: "NeoForge" },
                              { value: "vanilla", label: "Vanilla" },
                            ]}
                            onChange={(loader) => void patch(preset, { loader })}
                            width={116}
                            buttonClassName="h-8 !text-[11.5px]"
                          />
                        </Field>
                        <Field label="Minecraft">
                          <Select
                            value={preset.minecraft}
                            options={(MC_VERSIONS.includes(preset.minecraft)
                              ? MC_VERSIONS
                              : [preset.minecraft, ...MC_VERSIONS]
                            ).map((version) => ({
                              value: version,
                              label: version,
                            }))}
                            onChange={(minecraft) => void patch(preset, { minecraft })}
                            width={104}
                            buttonClassName="h-8 !text-[11.5px]"
                          />
                        </Field>
                      </div>
                    )}

                    <div className="flex items-center gap-2 px-3 pt-2.5">
                      <p className="text-[10px] font-medium uppercase tracking-[0.12em] text-dim">
                        {preset.mods.length} mod{preset.mods.length === 1 ? "" : "s"}
                      </p>
                      {locked ? (
                        <Button
                          variant="secondary"
                          className="ml-auto !h-7 !px-2.5 !text-[10.5px]"
                          onClick={() => void duplicate(preset)}
                        >
                          <Copy size={11} /> Duplicate to edit
                        </Button>
                      ) : (
                        <Button
                          variant="primary"
                          className="ml-auto !h-7 !px-2.5 !text-[10.5px]"
                          onClick={() => setPicker(preset)}
                        >
                          <Plus size={12} /> Add mods
                        </Button>
                      )}
                    </div>

                    {preset.mods.length === 0 ? (
                      <div className="px-4 py-6 text-center">
                        <p className="text-[12px] text-soft">No mods in this preset yet</p>
                        <p className="mx-auto mt-1 max-w-sm text-[11px] leading-relaxed text-dim">
                          {locked
                            ? "Duplicate the preset to make an editable copy, then add the mods you want."
                            : "Use Add mods to search Modrinth or CurseForge and pin exact builds — no throwaway profile needed."}
                        </p>
                      </div>
                    ) : (
                      <div className="max-h-[320px] space-y-1 overflow-y-auto p-2">
                        {preset.mods.map((mod) => (
                          <div
                            key={`${preset.id}-${mod.name}`}
                            className="flex items-center gap-2.5 rounded-md px-2 py-1.5 hover:bg-[#181A22]"
                          >
                            <span className="flex h-6 w-6 flex-none items-center justify-center rounded bg-[#1B1D26] text-[9px] uppercase text-dim">
                              {mod.source === "curseforge" ? "cf" : "mr"}
                            </span>
                            <div className="min-w-0 flex-1">
                              <p className="truncate text-[12px] text-soft">
                                {mod.title || mod.name}
                              </p>
                              {mod.description && (
                                <p className="truncate text-[10px] text-dim">
                                  {mod.description}
                                </p>
                              )}
                            </div>
                            <span
                              className="flex-none text-[10px] text-dim"
                              title={
                                mod.versionId
                                  ? "Pinned build: this exact file is installed"
                                  : "Newest matching build is picked when the preset is installed"
                              }
                            >
                              {mod.versionId ? "pinned" : "auto"}
                            </span>
                            {!locked && (
                              <button
                                title={`Remove ${mod.title || mod.name} from the preset`}
                                onClick={() => void dropMod(preset, mod.name)}
                                className="flex-none rounded-md p-1 text-dim transition-colors hover:bg-[#2B1517] hover:text-[#FF8F88]"
                              >
                                <Trash2 size={12} />
                              </button>
                            )}
                          </div>
                        ))}
                      </div>
                    )}
                  </div>
                )}
              </div>
            );
          })}

          {presets.length === 0 && (
            <EmptyState
              icon={<Layers size={22} />}
              title="No presets"
              body="Built-in presets ship with the launcher. If you deleted them, reinstall or import a .json."
            />
          )}
        </div>
      </div>

      <Modal
        open={comparing}
        onClose={() => setComparing(false)}
        title="Compare presets"
        width={620}
      >
        <div className="grid grid-cols-2 gap-3">
          <Select
            value={a}
            options={presets.map((preset) => ({ value: preset.id, label: preset.name }))}
            onChange={setA}
            placeholder="First preset"
          />
          <Select
            value={b}
            options={presets.map((preset) => ({ value: preset.id, label: preset.name }))}
            onChange={setB}
            placeholder="Second preset"
          />
        </div>
        <Button
          variant="secondary"
          className="mt-3"
          disabled={!a || !b || a === b}
          onClick={async () => {
            try {
              setDiff(await api.presetDiff(a!, b!));
            } catch (error) {
              toast(String(error), "error");
            }
          }}
        >
          Compare
        </Button>

        {diff.length > 0 && (
          <div className="mt-3 max-h-[300px] space-y-1 overflow-y-auto">
            {diff.map((entry) => (
              <div
                key={entry.name + entry.status}
                className="flex items-center gap-2 rounded-md bg-[#12131A] px-2.5 py-1.5"
              >
                <Badge tone={entry.status === "onlyA" ? "bad" : "good"}>
                  {entry.status === "onlyA" ? "only in first" : "only in second"}
                </Badge>
                <span className="min-w-0 flex-1 truncate text-[12px] text-soft">
                  {entry.name}
                </span>
                {entry.description && (
                  <span className="max-w-[45%] truncate text-[10px] text-dim">
                    {entry.description}
                  </span>
                )}
              </div>
            ))}
          </div>
        )}
      </Modal>
    </div>
  );
}

function IconButton({
  children,
  title,
  onClick,
  danger,
}: {
  children: React.ReactNode;
  title: string;
  onClick: () => void;
  danger?: boolean;
}) {
  return (
    <button
      title={title}
      onClick={onClick}
      className={
        danger
          ? "rounded-md p-1.5 text-dim transition-colors hover:bg-[#2B1517] hover:text-[#FF8F88]"
          : "rounded-md p-1.5 text-dim transition-colors hover:bg-[#1F212A] hover:text-ink"
      }
    >
      {children}
    </button>
  );
}
