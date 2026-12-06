import { open } from "@tauri-apps/plugin-dialog";
import {
  Check,
  ExternalLink,
  ImageUp,
  RotateCw,
  Settings2,
  Shirt,
  RefreshCw,
  UserRound,
  X,
  ZoomIn,
} from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";
import { api } from "../api";
import { PlayerRig, useSkinInfo } from "../components/PlayerRig";
import { Button, Toggle } from "../components/ui";
import { useActiveSkinUrl } from "../hooks/useSkin";
import { activeAccount, useLauncher } from "../store";

interface Preview {
  path: string;
  url: string;
  name: string;
}

/**
 * nrc's skin screen, rebuilt with the launcher's canvas rig: one large player,
 * drag to turn them, Change opens a PNG, the new skin is previewed before it is
 * uploaded, and a PNG dropped on the window is previewed the same way.
 */
export function SkinsPage({
  onOpenAccount,
  onDone,
}: {
  onOpenAccount: () => void;
  onDone: () => void;
}) {
  const account = useLauncher((s) => activeAccount(s));
  const accounts = useLauncher((s) => s.accounts);
  const refresh = useLauncher((s) => s.refresh);
  const toast = useLauncher((s) => s.toast);
  const pendingSkin = useLauncher((s) => s.pendingSkin);
  const setPendingSkin = useLauncher((s) => s.setPendingSkin);

  const skinUrl = useActiveSkinUrl();
  const currentSkin = useSkinInfo(skinUrl);

  const [preview, setPreview] = useState<Preview | null>(null);
  const previewInfo = useSkinInfo(preview?.url ?? null);
  const [saving, setSaving] = useState(false);
  const [picking, setPicking] = useState(false);
  const [angle, setAngle] = useState(-22);
  const [size, setSize] = useState(320);
  const [spin, setSpin] = useState(true);
  const [zoom, setZoom] = useState(true);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [refreshing, setRefreshing] = useState(false);
  const [dragging, setDragging] = useState(false);
  const drag = useRef<{ x: number; angle: number } | null>(null);

  // The window-level drop handler stores the path and switches here.
  const loadPreview = useCallback(
    async (path: string) => {
      try {
        const file = await api.readSkinFile(path);
        const blob = new Blob([new Uint8Array(file.bytes)], { type: "image/png" });
        const url = URL.createObjectURL(blob);
        setPreview((current) => {
          if (current) URL.revokeObjectURL(current.url);
          return {
            path,
            url,
            name: path.split(/[\\/]/).pop() ?? "skin.png",
          };
        });
      } catch (error) {
        toast(String(error), "error");
      }
    },
    [toast],
  );

  useEffect(() => {
    if (!pendingSkin) return;
    setPendingSkin(null);
    void loadPreview(pendingSkin);
  }, [pendingSkin, loadPreview, setPendingSkin]);

  // nrc re-reads the Mojang profile on open; without this a skin changed on
  // minecraft.net would stay stale behind the cached PNG until the next login.
  useEffect(() => {
    if (!account || account.kind !== "msa") return;
    let cancelled = false;
    void api
      .refreshSkin(account.id)
      .then(() => {
        if (!cancelled) void refresh();
      })
      .catch(() => undefined);
    return () => {
      cancelled = true;
    };
  }, [account?.id, account?.kind, refresh]);

  async function refreshLive() {
    if (!account) return;
    setRefreshing(true);
    try {
      await api.refreshSkin(account.id);
      await refresh();
      toast("Skin refreshed from your Minecraft profile", "success");
    } catch (error) {
      toast(String(error), "error");
    } finally {
      setRefreshing(false);
    }
  }

  useEffect(
    () => () => {
      if (preview) URL.revokeObjectURL(preview.url);
    },
    [preview],
  );

  async function pickSkin() {
    setPicking(true);
    try {
      const path = await open({
        multiple: false,
        filters: [{ name: "Minecraft skin", extensions: ["png"] }],
      });
      if (typeof path === "string") await loadPreview(path);
    } catch (error) {
      toast(String(error), "error");
    } finally {
      setPicking(false);
    }
  }

  async function saveSkin() {
    if (!account || !preview || !previewInfo) return;
    setSaving(true);
    try {
      await api.savePlayerSkin(account.id, preview.path, previewInfo.slim);
      setPreview(null);
      await refresh();
      toast("Skin saved to your Minecraft profile", "success");
      // nrc returns to the previous screen once the upload succeeds.
      onDone();
    } catch (error) {
      toast(String(error), "error");
    } finally {
      setSaving(false);
    }
  }

  function cancelPreview() {
    setPreview(null);
  }

  const canUpload = account?.kind === "msa";

  return (
    <div className="relative flex h-full flex-col overflow-hidden">
      <div
        className="pointer-events-none absolute inset-0"
        style={{
          background:
            "radial-gradient(60% 55% at 50% 34%, rgb(var(--accent-rgb) / 0.13), transparent 70%)",
        }}
      />

      <div className="relative flex h-14 flex-none items-center justify-between px-6">
        <div className="flex items-center gap-2.5">
          <span className="flex h-8 w-8 items-center justify-center rounded-lg bg-[#1B1D26] text-accent">
            <Shirt size={15} />
          </span>
          <div>
            <h1 className="text-[15px] font-medium leading-tight text-ink">Skins</h1>
            <p className="text-[10.5px] text-dim">
              {preview ? "Preview — not saved yet" : "Your Minecraft profile skin"}
            </p>
          </div>
        </div>
        <div className="flex items-center gap-2">
          <button
            onClick={onOpenAccount}
            className="flex items-center gap-2 rounded-lg border border-[#262832] bg-[#15161D] px-2.5 py-1.5 text-[11.5px] text-soft transition-colors hover:border-[#343744] hover:text-ink"
          >
            <UserRound size={12} />
            {account?.name ?? "No account"}
            {account?.kind === "offline" && (
              <span className="text-[9.5px] uppercase tracking-wider text-dim">offline</span>
            )}
          </button>
          <button
            onClick={() => void refreshLive()}
            title="Refresh from your Minecraft profile"
            className="rounded-lg border border-[#262832] bg-[#15161D] p-2 text-dim transition-colors hover:text-ink"
          >
            <RefreshCw size={14} className={refreshing ? "animate-spin" : undefined} />
          </button>
          <button
            onClick={() => setSettingsOpen((value) => !value)}
            title="Skin viewer settings"
            className={`rounded-lg border p-2 transition-colors ${
              settingsOpen
                ? "border-accent/40 bg-accent/10 text-accent"
                : "border-[#262832] bg-[#15161D] text-dim hover:text-ink"
            }`}
          >
            <Settings2 size={14} />
          </button>
        </div>
      </div>

      {settingsOpen && (
        <div className="absolute right-6 top-[58px] z-20 w-[250px] animate-pop rounded-xl border border-[#2A2C36] bg-[#15161D] p-3 shadow-[0_18px_40px_rgba(0,0,0,0.55)]">
          <p className="mb-2 text-[10px] font-medium uppercase tracking-[0.14em] text-dim">
            Viewer
          </p>
          <div className="space-y-2.5">
            <Toggle
              checked={spin}
              onChange={setSpin}
              label="Rotate the player"
            />
            <Toggle
              checked={zoom}
              onChange={setZoom}
              label="Scroll to zoom"
            />
          </div>
          <p className="mt-3 border-t border-[#24262F] pt-2 text-[10.5px] leading-relaxed text-dim">
            Drag the player horizontally to turn them. The settings are remembered
            for this session.
          </p>
        </div>
      )}

      <div
        className="relative min-h-0 flex-1 cursor-grab select-none active:cursor-grabbing"
        onPointerDown={(event) => {
          drag.current = { x: event.clientX, angle };
          setDragging(true);
          event.currentTarget.setPointerCapture(event.pointerId);
        }}
        onPointerMove={(event) => {
          if (!drag.current) return;
          setAngle(drag.current.angle + (event.clientX - drag.current.x) * 0.55);
        }}
        onPointerUp={() => {
          drag.current = null;
          setDragging(false);
        }}
        onPointerCancel={() => {
          drag.current = null;
          setDragging(false);
        }}
        onWheel={(event) => {
          if (!zoom) return;
          setSize((current) =>
            Math.max(220, Math.min(400, current - Math.sign(event.deltaY) * 18)),
          );
        }}
        title="Drag to rotate"
      >
        <div className="pointer-events-none absolute inset-x-0 bottom-16 flex justify-center">
          <div
            className="h-10 w-[220px] rounded-[50%]"
            style={{
              background:
                "radial-gradient(closest-side, rgb(var(--accent-rgb) / 0.22), transparent)",
            }}
          />
        </div>

        <div className="flex h-full flex-col items-center justify-center">
          <PlayerRig
            skin={previewInfo ?? currentSkin}
            size={size}
            angle={angle}
            spin={spin && !dragging}
            className="relative"
          />
          <div className="relative mt-1 flex items-center gap-2 text-[11px] text-dim">
            <RotateCw size={11} />
            Drag to rotate
            {zoom && (
              <>
                <span className="text-[#3A3C47]">·</span>
                <ZoomIn size={11} /> Scroll to zoom
              </>
            )}
          </div>
        </div>
      </div>

      <div className="relative flex-none px-6 pb-7 pt-1">
        <div className="mx-auto flex w-full max-w-[560px] flex-col items-center gap-2.5">
          {preview ? (
            <>
              <div className="flex items-center gap-2 rounded-lg border border-[#2A2C36] bg-[#12131A]/80 px-3 py-1.5">
                <span className="max-w-[260px] truncate text-[11.5px] text-soft">
                  {preview.name}
                </span>
                <span className="text-[10px] uppercase tracking-wider text-dim">
                  {previewInfo ? (previewInfo.slim ? "slim" : "classic") : "reading…"}
                </span>
              </div>
              <div className="flex gap-2">
                <Button variant="secondary" onClick={cancelPreview} disabled={saving}>
                  <X size={13} /> Cancel
                </Button>
                <Button
                  variant="primary"
                  loading={saving}
                  disabled={!previewInfo || !canUpload}
                  onClick={() => void saveSkin()}
                >
                  <Check size={14} /> Save skin
                </Button>
              </div>
              {!canUpload && (
                <p className="text-[10.5px] text-dim">
                  Sign in with a Microsoft account to upload a skin.
                </p>
              )}
            </>
          ) : (
            <>
              <div className="flex flex-wrap items-center justify-center gap-2">
                <Button
                  variant="primary"
                  loading={picking}
                  disabled={!canUpload}
                  onClick={() => void pickSkin()}
                >
                  <ImageUp size={14} /> Change skin
                </Button>
                <Button variant="secondary" onClick={onOpenAccount}>
                  <UserRound size={13} /> Manage accounts
                </Button>
                <Button
                  variant="ghost"
                  title="Open the skin page on minecraft.net"
                  onClick={() =>
                    void api.openUrl("https://www.minecraft.net/en-us/profile/skin")
                  }
                >
                  <ExternalLink size={13} />
                </Button>
              </div>
              <p className="text-[10.5px] text-dim">
                Drop a 64×64 PNG on the window, or choose one. Slim and classic
                models are detected from the texture.
              </p>
              {!canUpload && (
                <p className="text-[10.5px] text-dim">
                  {account
                    ? "Offline accounts use the default skin. Sign in with Microsoft to upload."
                    : "Add a Microsoft account to change your skin."}
                </p>
              )}
            </>
          )}

          {accounts.length > 1 && (
            <div className="mt-1 flex items-center gap-1.5">
              {accounts.map((item) => (
                <button
                  key={item.id}
                  onClick={async () => {
                    await api.setActiveAccount(item.id);
                    await useLauncher.getState().refresh();
                  }}
                  className={`rounded-md border px-2 py-1 text-[10.5px] transition-colors ${
                    account?.id === item.id
                      ? "border-accent/40 bg-accent/10 text-accent"
                      : "border-[#262832] text-dim hover:text-soft"
                  }`}
                >
                  {item.name}
                </button>
              ))}
            </div>
          )}
        </div>
      </div>
    </div>
  );
}
