import { useEffect, useState } from "react";
import { api } from "../api";
import { usePresence } from "../lib/presence";
import { loaderName } from "../lib/profileLabel";
import { useLauncher } from "../store";
import type { ModHit, ModVersion, Profile } from "../types";
import { Button, Modal, Spinner } from "./ui";

/** Lets you pick exactly which build of a mod or pack to install, newest first. */
export function ModInstallModal({
  profile,
  hit,
  source,
  kind = "mod",
  onClose,
  onInstalled,
}: {
  profile: Profile;
  hit: ModHit;
  source: "modrinth" | "curseforge";
  kind?: "mod" | "resourcepack" | "shader";
  onClose: () => void;
  onInstalled: () => Promise<void> | void;
}) {
  const toast = useLauncher((s) => s.toast);
  const [versions, setVersions] = useState<ModVersion[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [installing, setInstalling] = useState<string | null>(null);

  usePresence(
    installing
      ? kind === "mod"
        ? "Installing a mod"
        : "Installing a pack"
      : kind === "mod"
        ? "Looking at a mod"
        : "Looking at a pack",
    kind === "mod"
      ? `${hit.title} · ${loaderName(profile.loader)} ${profile.minecraft}`
      : `${hit.title} · Minecraft ${profile.minecraft}`,
  );

  useEffect(() => {
    let cancelled = false;
    const project = source === "curseforge" ? hit.projectId : hit.slug || hit.projectId;
    const request =
      kind === "mod"
        ? source === "curseforge"
          ? api.curseforgeFiles(project, profile.loader, profile.minecraft)
          : api.modVersions(project, profile.loader, profile.minecraft)
        : api.packVersions(project, profile.minecraft, kind, source);
    void request
      .then((list) => {
        if (cancelled) return;
        setVersions(
          [...list].sort((a, b) =>
            (b.datePublished ?? "").localeCompare(a.datePublished ?? ""),
          ),
        );
      })
      .catch((caught) => {
        if (!cancelled) setError(String(caught));
      });
    return () => {
      cancelled = true;
    };
  }, [hit.projectId, hit.slug, kind, profile.loader, profile.minecraft, source]);

  async function install(version: ModVersion) {
    setInstalling(version.id);
    try {
      if (kind === "mod") {
        await api.addModVersion(profile.id, hit, version, source);
      } else {
        await api.installPackVersion(profile.id, hit, version, kind);
      }
      await onInstalled();
      toast(`${hit.title} ${version.versionNumber} added`, "success");
    } catch (caught) {
      toast(String(caught), "error");
    } finally {
      setInstalling(null);
    }
  }

  return (
    <Modal open onClose={onClose} title={`Choose a version — ${hit.title}`} width={560}>
      {error && <p className="text-[12px] text-[#FF8F88]">{error}</p>}
      {!versions && !error && (
        <div className="flex justify-center py-6">
          <Spinner />
        </div>
      )}
      {versions && versions.length === 0 && (
        <p className="py-4 text-center text-[12px] text-dim">
          No compatible builds for{" "}
          {kind === "mod" ? `${profile.loader} ${profile.minecraft}` : `Minecraft ${profile.minecraft}`}.
        </p>
      )}
      <div className="max-h-[340px] space-y-1 overflow-y-auto">
        {versions?.map((version, index) => (
          <div
            key={version.id}
            className="flex items-center gap-3 rounded-md px-2.5 py-2 transition-colors hover:bg-[#1C1E27]"
          >
            <span className="min-w-0 flex-1">
              <span className="flex items-center gap-2 truncate text-[12px] text-ink">
                <span className="truncate">{version.name || version.versionNumber}</span>
                {index === 0 && (
                  <span className="flex-none rounded bg-[#0E3340] px-1.5 py-0.5 text-[9px] uppercase text-accent">
                    newest
                  </span>
                )}
              </span>
              <span className="block truncate text-[10px] text-dim">
                {version.versionType} · {version.gameVersions.join(", ")}
              </span>
            </span>
            <Button
              variant={index === 0 ? "primary" : "secondary"}
              className="!h-7 !px-2 !text-[11px]"
              loading={installing === version.id}
              onClick={() => void install(version)}
            >
              Install
            </Button>
          </div>
        ))}
      </div>
    </Modal>
  );
}
