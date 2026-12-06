import { useEffect, useState } from "react";
import { api } from "../api";
import { activeAccount, useLauncher } from "../store";
import { useSkinInfo, type SkinInfo } from "../components/PlayerRig";
import steve from "../assets/skins/steve.png";

export const DEFAULT_SKIN = steve;

/**
 * Turns the signed-in account's Mojang skin into an object URL the rig can
 * render. Falls back to the vanilla Steve texture when no account is selected.
 */
export function useActiveSkinUrl(): string {
  const account = useLauncher(activeAccount);
  const [url, setUrl] = useState<string>(DEFAULT_SKIN);

  useEffect(() => {
    let objectUrl: string | null = null;
    let cancelled = false;

    if (!account) {
      setUrl(DEFAULT_SKIN);
      return;
    }

    void (async () => {
      try {
        const data = await api.skinTexture(account.id);
        if (cancelled) return;
        if (data?.bytes?.length) {
          const blob = new Blob([new Uint8Array(data.bytes)], {
            type: "image/png",
          });
          objectUrl = URL.createObjectURL(blob);
          setUrl(objectUrl);
          return;
        }
      } catch {
        // fall through to the default texture
      }
      if (!cancelled) setUrl(DEFAULT_SKIN);
    })();

    return () => {
      cancelled = true;
      if (objectUrl) URL.revokeObjectURL(objectUrl);
    };
    // skinUrl changes after an upload, which invalidates the cached texture.
  }, [account?.id, account?.skinUrl]);

  return url;
}

export function useActiveSkin(): SkinInfo | null {
  return useSkinInfo(useActiveSkinUrl());
}
