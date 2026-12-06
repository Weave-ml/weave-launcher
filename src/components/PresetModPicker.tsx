import { ArrowLeft, Check, Download, Plus, Search } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import { api } from "../api";
import { useLauncher } from "../store";
import type { ModHit, ModVersion, Preset } from "../types";
import { Badge, Button, Spinner } from "./ui";

/**
 * The presets page's "add mods" browser. It pins an exact build, just like the
 * profile mod picker, but writes into the preset instead of an instance so the
 * mod set can be built without creating a throwaway profile first.
 */
export function PresetModPicker({
  preset,
  onClose,
  onChanged,
}: {
  preset: Preset;
  onClose: () => void;
  onChanged: () => Promise<void>;
}) {
  const toast = useLauncher((state) => state.toast);
  const [source, setSource] = useState<"modrinth" | "curseforge">("modrinth");
  const [query, setQuery] = useState("");
  const [hits, setHits] = useState<ModHit[]>([]);
  const [searching, setSearching] = useState(false);
  const [hit, setHit] = useState<ModHit | null>(null);
  const [versions, setVersions] = useState<ModVersion[]>([]);
  const [loadingVersions, setLoadingVersions] = useState(false);
  const [adding, setAdding] = useState<string | null>(null);
  const [added, setAdded] = useState<string | null>(null);

  const loader = preset.loader === "vanilla" ? "" : preset.loader;

  const search = useCallback(
    async (text: string, nextSource: "modrinth" | "curseforge" = source) => {
      setSearching(true);
      try {
        const page =
          nextSource === "curseforge"
            ? await api.curseforgeSearch(text, loader, preset.minecraft, 0)
            : await api.searchMods(text, loader, preset.minecraft, 0);
        setHits(page.hits);
      } catch (error) {
        setHits([]);
        toast(String(error), "error");
      } finally {
        setSearching(false);
      }
    },
    [loader, preset.minecraft, source, toast],
  );

  useEffect(() => {
    void search("");
    // only the target and source change the default list
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [loader, preset.minecraft, source]);

  async function loadVersions(next: ModHit) {
    setHit(next);
    setAdded(null);
    setLoadingVersions(true);
    try {
      const project = source === "curseforge" ? next.projectId : next.slug || next.projectId;
      const list =
        source === "curseforge"
          ? await api.curseforgeFiles(project, loader, preset.minecraft)
          : await api.modVersions(project, loader, preset.minecraft);
      setVersions(list);
    } catch (error) {
      setVersions([]);
      toast(String(error), "error");
    } finally {
      setLoadingVersions(false);
    }
  }

  async function install(version: ModVersion) {
    if (!hit) return;
    setAdding(version.id);
    try {
      // CurseForge files are addressed by the numeric project id; its page slug
      // is useless to the install path, exactly like add_mod_version.
      const name = source === "curseforge" ? hit.projectId : hit.slug || hit.projectId;
      await api.addPresetMod(
        preset.id,
        source,
        name,
        hit.title,
        name,
        version.id,
        version.file?.url ?? null,
        hit.description || null,
      );
      await onChanged();
      setAdded(version.id);
      toast(`${hit.title} ${version.versionNumber} pinned to ${preset.name}`, "success");
    } catch (error) {
      toast(String(error), "error");
    } finally {
      setAdding(null);
    }
  }

  const existing = new Set(preset.mods.map((mod) => mod.name.toLowerCase()));

  return (
    <div className="flex h-full flex-col">
      <div className="flex h-11 flex-none items-center gap-2 border-b border-[#1C1D24] px-5 text-[11px] uppercase tracking-[0.14em] text-muted">
        <button
          onClick={onClose}
          className="flex flex-none items-center gap-1.5 transition-colors hover:text-ink"
        >
          <ArrowLeft size={13} /> Presets
        </button>
        <span className="text-[#33363F]">/</span>
        <span className="min-w-0 truncate normal-case tracking-normal text-ink">
          Add mods to {preset.name}
        </span>
        <Badge tone="accent">{preset.loader}</Badge>
        <Badge>{preset.minecraft}</Badge>
        <span className="ml-auto flex-none normal-case tracking-normal text-[10.5px] text-dim">
          {preset.mods.length} mods in this preset
        </span>
      </div>

      <div className="flex flex-none flex-wrap items-center gap-2 border-b border-[#1A1B22] px-5 py-3">
        <div className="flex rounded-lg border border-[#24262F] bg-[#13141A] p-0.5">
          {(["modrinth", "curseforge"] as const).map((entry) => (
            <button
              key={entry}
              onClick={() => {
                setSource(entry);
                setHit(null);
              }}
              className={`rounded-md px-3 py-1.5 text-[11.5px] transition-colors ${
                source === entry ? "bg-[#22242D] text-ink" : "text-dim hover:text-soft"
              }`}
            >
              {entry === "modrinth" ? "Modrinth" : "CurseForge"}
            </button>
          ))}
        </div>
        <div className="relative min-w-[220px] flex-1">
          <Search size={13} className="absolute left-2.5 top-1/2 -translate-y-1/2 text-dim" />
          <input
            className="input !pl-8"
            placeholder={`Search ${source === "modrinth" ? "Modrinth" : "CurseForge"}…`}
            value={query}
            autoFocus
            onChange={(event) => setQuery(event.target.value)}
            onKeyDown={(event) => {
              if (event.key === "Enter") {
                setHit(null);
                void search(query);
              }
            }}
          />
        </div>
        <Button
          variant="secondary"
          loading={searching}
          onClick={() => {
            setHit(null);
            void search(query);
          }}
        >
          Search
        </Button>
        <span className="text-[10.5px] text-dim">
          Builds are pinned exactly, so the preset installs the same files for everyone.
        </span>
      </div>

      <div className="min-h-0 flex-1 overflow-y-auto p-4">
      {hit ? (
        <div>
          <button
            onClick={() => {
              setHit(null);
              setAdded(null);
            }}
            className="mb-2 flex items-center gap-1.5 text-[11px] text-dim transition-colors hover:text-soft"
          >
            <ArrowLeft size={12} /> Back to results
          </button>
          <div className="mb-3 flex items-center gap-3 rounded-lg border border-[#24262F] bg-[#12131A] px-3 py-2.5">
            {hit.iconUrl ? (
              <img src={hit.iconUrl} alt="" className="h-9 w-9 rounded object-cover" />
            ) : (
              <span className="flex h-9 w-9 items-center justify-center rounded bg-[#1B1D26] text-[10px] text-dim">
                {source === "curseforge" ? "cf" : "mr"}
              </span>
            )}
            <div className="min-w-0 flex-1">
              <p className="truncate text-[13px] text-ink">{hit.title}</p>
              <p className="truncate text-[11px] text-dim">{hit.description}</p>
            </div>
          </div>

          {loadingVersions ? (
            <div className="flex justify-center py-8">
              <Spinner size={20} />
            </div>
          ) : versions.length === 0 ? (
            <p className="rounded-lg border border-dashed border-[#2A2C36] px-4 py-8 text-center text-[12px] text-dim">
              No {preset.minecraft} {preset.loader} builds for this project.
            </p>
          ) : (
            <div className="space-y-1">
              {versions.map((version) => (
                <div
                  key={version.id}
                  className="flex items-center gap-2 rounded-lg border border-transparent px-2.5 py-2 hover:border-[#24262F] hover:bg-[#15171D]"
                >
                  <div className="min-w-0 flex-1">
                    <p className="truncate text-[12px] text-soft">{version.versionNumber}</p>
                    <p className="truncate text-[10px] text-dim">
                      {version.name} · {version.gameVersions.slice(0, 3).join(", ")}
                    </p>
                  </div>
                  <Badge
                    tone={
                      version.versionType === "release"
                        ? "good"
                        : version.versionType === "beta"
                          ? "gold"
                          : "default"
                    }
                  >
                    {version.versionType}
                  </Badge>
                  <Button
                    variant={added === version.id ? "secondary" : "primary"}
                    className="!h-7 !px-2.5 !text-[11px]"
                    loading={adding === version.id}
                    disabled={!version.file || added === version.id}
                    onClick={() => void install(version)}
                  >
                    {added === version.id ? (
                      <>
                        <Check size={12} /> Added
                      </>
                    ) : (
                      <>
                        <Plus size={12} /> Add
                      </>
                    )}
                  </Button>
                </div>
              ))}
            </div>
          )}
        </div>
      ) : (
        <div className="space-y-1">
          {searching && hits.length === 0 ? (
            <div className="flex justify-center py-10">
              <Spinner size={20} />
            </div>
          ) : hits.length === 0 ? (
            <div className="rounded-lg border border-dashed border-[#2A2C36] px-4 py-10 text-center">
              <Download size={20} className="mx-auto mb-2 text-dim" />
              <p className="text-[12px] text-soft">Nothing found</p>
              <p className="mt-1 text-[11px] text-dim">
                Try another name, or check the preset's Minecraft version.
              </p>
            </div>
          ) : (
            hits.map((entry) => {
                                const name = (
                    source === "curseforge" ? entry.projectId : entry.slug || entry.projectId
                  ).toLowerCase();
              return (
                <button
                  key={`${entry.projectId}-${entry.slug}`}
                  onClick={() => void loadVersions(entry)}
                  className="flex w-full items-center gap-3 rounded-lg border border-transparent px-2.5 py-2 text-left transition-colors hover:border-[#24262F] hover:bg-[#15171D]"
                >
                  {entry.iconUrl ? (
                    <img src={entry.iconUrl} alt="" className="h-8 w-8 flex-none rounded object-cover" />
                  ) : (
                    <span className="flex h-8 w-8 flex-none items-center justify-center rounded bg-[#1B1D26] text-[9px] uppercase text-dim">
                      {source === "curseforge" ? "cf" : "mr"}
                    </span>
                  )}
                  <div className="min-w-0 flex-1">
                    <div className="flex items-center gap-2">
                      <p className="truncate text-[12.5px] text-ink">{entry.title}</p>
                      {existing.has(name) && <Badge tone="accent">in preset</Badge>}
                    </div>
                    <p className="truncate text-[10.5px] text-dim">{entry.description}</p>
                  </div>
                  <span className="flex-none text-[10px] tabular-nums text-dim">
                    {entry.downloads >= 1_000_000
                      ? `${(entry.downloads / 1_000_000).toFixed(1)}M`
                      : entry.downloads >= 1000
                        ? `${Math.round(entry.downloads / 1000)}k`
                        : entry.downloads}
                  </span>
                  <Plus size={13} className="flex-none text-dim" />
                </button>
              );
            })
          )}
        </div>
      )}

      </div>
    </div>
  );
}
