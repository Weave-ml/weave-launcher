import { getCurrentWindow } from "@tauri-apps/api/window";
import { FileText, Minus, Pause, Play, Upload, X } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { api } from "../api";

/**
 * The body of the `logs-<profile>` window. Tauri's window label carries the
 * profile id, so the same index.html can serve both the launcher and this view
 * without any router.
 */
export function LogsWindow({ profileId }: { profileId: string }) {
  const [text, setText] = useState("");
  const [name, setName] = useState("Instance");
  const [follow, setFollow] = useState(true);
  const [uploading, setUploading] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);
  const bottomRef = useRef<HTMLDivElement | null>(null);
  const win = getCurrentWindow();

  useEffect(() => {
    void api
      .bootstrap()
      .then((data) => {
        const profile = data.profiles.find((item) => item.id === profileId);
        if (profile) setName(profile.name);
      })
      .catch(() => undefined);
  }, [profileId]);

  useEffect(() => {
    let cancelled = false;
    const tick = async () => {
      try {
        const next = await api.readLog(profileId);
        if (!cancelled) setText(next);
      } catch {
        // the log file may not exist until the game starts
      }
    };
    void tick();
    const timer = window.setInterval(tick, 1500);
    return () => {
      cancelled = true;
      window.clearInterval(timer);
    };
  }, [profileId]);

  useEffect(() => {
    if (follow) bottomRef.current?.scrollIntoView({ block: "end" });
  }, [text, follow]);

  return (
    <div className="flex h-screen flex-col bg-[#0A0B0F]">
      <header
        data-tauri-drag-region
        className="flex h-10 flex-none items-center gap-2 border-b border-[#1B1D26] bg-[#0E0F14] px-3"
      >
        <FileText size={13} className="flex-none text-accent" />
        <span className="min-w-0 flex-1 truncate text-[12px] text-soft" data-tauri-drag-region>
          Logs — {name}
        </span>
        <button
          title="Upload this log to mclo.gs"
          disabled={uploading}
          onClick={async () => {
            setUploading(true);
            setNotice(null);
            try {
              const url = await api.uploadLog(profileId);
              setNotice(url);
              await api.openUrl(url);
            } catch (error) {
              setNotice(String(error));
            } finally {
              setUploading(false);
            }
          }}
          className="rounded p-1.5 text-dim transition-colors hover:bg-[#1A1B22] hover:text-soft disabled:opacity-50"
        >
          <Upload size={13} className={uploading ? "animate-pulse" : undefined} />
        </button>
        <button
          title={follow ? "Pause following" : "Follow the log"}
          onClick={() => setFollow((current) => !current)}
          className="rounded p-1.5 text-dim transition-colors hover:bg-[#1A1B22] hover:text-soft"
        >
          {follow ? <Pause size={12} /> : <Play size={12} />}
        </button>
        <button
          title="Minimize"
          onClick={() => void win.minimize()}
          className="rounded p-1.5 text-dim transition-colors hover:bg-[#1A1B22] hover:text-soft"
        >
          <Minus size={13} />
        </button>
        <button
          title="Close"
          onClick={() => void win.close()}
          className="rounded p-1.5 text-dim transition-colors hover:bg-[#3A1B1D] hover:text-[#FF8F88]"
        >
          <X size={14} />
        </button>
      </header>
      {notice && (
        <div className="flex-none border-b border-[#22242D] bg-[#12171C] px-3 py-1.5 text-[10.5px] text-accent">
          {notice.startsWith("http") ? `Uploaded: ${notice}` : notice}
        </div>
      )}
      <pre className="min-h-0 flex-1 select-text overflow-auto whitespace-pre-wrap p-3 font-mono text-[10.5px] leading-relaxed text-[#B9C4C9]">
        {text || "Waiting for the game log…"}
        <div ref={bottomRef} />
      </pre>
    </div>
  );
}
