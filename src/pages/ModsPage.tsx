import { Check, Download, Plus, Search } from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";
import { api } from "../api";
import { ModInstallModal } from "../components/ModInstallModal";
import { Select } from "../components/Select";
import { Badge, Button, Card, EmptyState, Spinner } from "../components/ui";
import { usePresence } from "../lib/presence";
import { describeProfile } from "../lib/profileLabel";
import { useLauncher } from "../store";
import type { ModHit } from "../types";

export function ModsPage() {
  const profiles = useLauncher((s) => s.profiles);
  const activeProfileId = useLauncher((s) => s.activeProfile);
  const refresh = useLauncher((s) => s.refresh);
  const toast = useLauncher((s) => s.toast);

  const [profileId, setProfileId] = useState(activeProfileId ?? "");
  const [source, setSource] = useState<"modrinth" | "curseforge">("modrinth");
  const [query, setQuery] = useState("");
  const [hits, setHits] = useState<ModHit[]>([]);
  const [loading, setLoading] = useState(false);
  const [picking, setPicking] = useState<ModHit | null>(null);
  const [offset, setOffset] = useState(0);
  const [total, setTotal] = useState(0);
  const [rescanning, setRescanning] = useState(false);
  const [installing, setInstalling] = useState<string | null>(null);

  // Mods cannot be attached to a vanilla profile, so it is not a target here.
  const moddable = profiles.filter((item) => item.loader !== "vanilla");
  const profile = moddable.find((item) => item.id === profileId) ?? moddable[0];
  // keep the newest profile object reachable without re-creating `search`
  const profileRef = useRef(profile);
  profileRef.current = profile;

  usePresence(
    query.trim() ? "Searching for mods" : "Browsing mods",
    profile ? describeProfile(profile) : "Discovering new mods",
  );

  useEffect(() => {
    const ids = profiles
      .filter((item) => item.loader !== "vanilla")
      .map((item) => item.id);
    setProfileId((current) => (ids.includes(current) ? current : ids[0] ?? ""));
  }, [profiles]);

  const search = useCallback(
    async (text: string, nextOffset = 0, append = false) => {
      const target = profileRef.current;
      if (!target) return;
      setLoading(true);
      try {
        const page =
          source === "curseforge"
            ? await api.curseforgeSearch(text, target.loader, target.minecraft, nextOffset)
            : await api.searchMods(text, target.loader, target.minecraft, nextOffset);
        setHits((current) => (append ? [...current, ...page.hits] : page.hits));
        setTotal(page.total);
        setOffset(nextOffset);
      } catch (error) {
        toast(String(error), "error");
      } finally {
        setLoading(false);
      }
    },
    [source, toast],
  );

  // Show the popular list immediately; searching is optional.
  useEffect(() => {
    setHits([]);
    if (profile) void search("", 0, false);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [profile?.id, profile?.loader, profile?.minecraft, source]);

  // A jar copied into mods/ by hand is invisible until it gets metadata.
  useEffect(() => {
    if (!profile) return;
    void api
      .syncLocalMods(profile.id)
      .then(() => refresh())
      .catch(() => undefined);
  }, [profile?.id, refresh]);

  async function installLatest(hit: ModHit) {
    if (!profile) return;
    setInstalling(hit.projectId);
    try {
      await api.addModLatest(profile.id, hit, source);
      await refresh();
      toast(`${hit.title} added`, "success");
    } catch (error) {
      toast(String(error), "error");
    } finally {
      setInstalling(null);
    }
  }

  return (
    <div className="mx-auto flex h-full max-w-[1180px] flex-col overflow-hidden">
      <div className="flex-none px-6 pt-5">
        <div className="flex flex-wrap items-end justify-between gap-3">
          <div>
            <h1 className="text-[19px] font-bold text-ink">Mods</h1>
            <p className="mt-0.5 text-[12px] text-dim">
              Browse Modrinth and CurseForge. Install takes the newest build; Version lets you pick one.
            </p>
          </div>
          <div className="flex items-center gap-2">
            <span className="text-[11px] text-dim">Target</span>
            <Select
              value={profile?.id ?? null}
              options={moddable.map((item) => ({
                value: item.id,
                label: item.name,
                hint: `${item.loader} · ${item.minecraft} · ${item.mods.length} mods`,
              }))}
              onChange={(value) => {
                setProfileId(value);
                setQuery("");
              }}
              className="w-[260px]"
            />
          </div>
        </div>

        <div className="mt-4 flex flex-wrap gap-2">
          <div className="relative min-w-[240px] flex-1">
            <Search
              size={14}
              className="pointer-events-none absolute left-3 top-1/2 -translate-y-1/2 text-dim"
            />
            <input
              className="input h-9 pl-8"
              placeholder={
                profile
                  ? `Search ${profile.loader} mods for ${profile.minecraft}…`
                  : "Search mods…"
              }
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
            className="w-[136px] flex-none"
          />
          <Button variant="primary" loading={loading} onClick={() => void search(query.trim(), 0, false)}>
            Search
          </Button>
          <Button
            variant="secondary"
            loading={rescanning}
            onClick={async () => {
              if (!profile) return;
              setRescanning(true);
              try {
                await api.syncLocalMods(profile.id);
                await refresh();
                toast("Mods folder rescanned", "success");
              } catch (error) {
                toast(String(error), "error");
              } finally {
                setRescanning(false);
              }
            }}
            title="Scan the active profile's mods folder for hand-copied jars"
          >
            Rescan
          </Button>
        </div>
      </div>

      <div className="min-h-0 flex-1 overflow-y-auto px-6 py-4">
        {!profile ? (
          <EmptyState
            icon={<Plus size={20} />}
            title={profiles.length > 0 ? "No moddable profile" : "No profile selected"}
            body={
              profiles.length > 0
                ? "Vanilla profiles don't load mods. Switch one to Fabric or NeoForge in its Settings, or create a modded profile."
                : "Create a profile first, then come back to fill it with mods."
            }
          />
        ) : loading && hits.length === 0 ? (
          <div className="flex justify-center py-16">
            <Spinner size={20} />
          </div>
        ) : hits.length === 0 ? (
          <EmptyState
            icon={<Search size={20} />}
            title="Nothing found"
            body={`No ${profile.loader} mods matched that for ${profile.minecraft}.`}
          />
        ) : (
          <div className="grid grid-cols-1 gap-2.5 xl:grid-cols-2">
            {hits.map((hit) => {
              // CurseForge entries store the numeric project id in `slug`;
              // Modrinth entries store the page slug.
              const installed = profile.mods.some(
                (mod) =>
                  mod.slug === hit.slug ||
                  (source === "curseforge" && mod.slug === hit.projectId),
              );
              return (
                <Card key={hit.projectId} className="flex items-start gap-3 p-3">
                  {hit.iconUrl ? (
                    <img src={hit.iconUrl} alt="" className="h-12 w-12 flex-none rounded-lg" />
                  ) : (
                    <span className="h-12 w-12 flex-none rounded-lg bg-[#22232C]" />
                  )}
                  <div className="min-w-0 flex-1">
                    <div className="flex items-center gap-2">
                      <p className="truncate text-[13px] font-medium text-ink">{hit.title}</p>
                      <Badge>{hit.author}</Badge>
                    </div>
                    <p className="line-clamp-2 text-[11px] leading-relaxed text-dim">
                      {hit.description}
                    </p>
                    <div className="mt-1.5 flex items-center justify-between">
                      <span className="flex items-center gap-1 text-[10px] text-dim">
                        <Download size={10} /> {hit.downloads.toLocaleString()}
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

        {hits.length > 0 && hits.length < total && (
          <div className="flex justify-center py-3">
            <Button
              variant="ghost"
              loading={loading}
              onClick={() => void search(query.trim(), offset + 20, true)}
            >
              Load more
            </Button>
          </div>
        )}
      </div>

      {picking && profile && (
        <ModInstallModal
          profile={profile}
          hit={picking}
          source={source}
          onClose={() => setPicking(null)}
          onInstalled={async () => {
            await refresh();
            setPicking(null);
          }}
        />
      )}
    </div>
  );
}
