import { getCurrentWindow } from "@tauri-apps/api/window";
import { FolderOpen, Minus, RefreshCw, SquareTerminal, X } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { api } from "../api";
import type { SessionInstance } from "../types";
import { Spinner } from "./ui";

function elapsed(started: number, ended: number | null): string {
  const seconds = Math.max(0, Math.floor(((ended ?? Date.now()) - started) / 1000));
  if (seconds < 60) return `${seconds}s`;
  const minutes = Math.floor(seconds / 60);
  if (minutes < 60) return `${minutes}m ${seconds % 60}s`;
  const hours = Math.floor(minutes / 60);
  return `${hours}h ${minutes % 60}m`;
}

function clock(started: number): string {
  return new Date(started).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
}

function statusOf(entry: SessionInstance): { label: string; dot: string; text: string } {
  if (entry.running) return { label: "Running", dot: "bg-good", text: "text-good" };
  if (entry.stopped) return { label: "Stopped", dot: "bg-gold", text: "text-gold" };
  if (entry.code !== null && entry.code !== 0) {
    return { label: `Crashed · exit ${entry.code}`, dot: "bg-[#FF4D4F]", text: "text-[#FF8F88]" };
  }
  // A process ended by a signal (including the OOM killer) has no exit code.
  // The crash dialog treats that as a crash, so the list must too.
  if (entry.code === null) {
    return { label: "Crashed · killed", dot: "bg-[#FF4D4F]", text: "text-[#FF8F88]" };
  }
  if (entry.code === 0) return { label: "Closed", dot: "bg-[#5A5D6B]", text: "text-muted" };
  return { label: "Exited", dot: "bg-[#5A5D6B]", text: "text-muted" };
}

/**
 * Body of the `instances` window: nrc's list of every game this launcher
 * started since it opened, with a live log pane for the selected launch.
 */
export function InstancesWindow() {
  const [entries, setEntries] = useState<SessionInstance[] | null>(null);
  const [selectedRunId, setSelectedRunId] = useState<string | null>(null);
  const [log, setLog] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [follow, setFollow] = useState(true);
  const bottomRef = useRef<HTMLDivElement | null>(null);
  const win = getCurrentWindow();
  const selectedRunning =
    entries?.find((entry) => entry.runId === selectedRunId)?.running ?? false;

  useEffect(() => {
    let cancelled = false;
    const load = async () => {
      try {
        const list = await api.sessionInstances();
        if (cancelled) return;
        setEntries(list);
        setError(null);
        setSelectedRunId((current) =>
          current && list.some((entry) => entry.runId === current)
            ? current
            : (list[0]?.runId ?? null),
        );
      } catch (caught) {
        if (!cancelled) setError(String(caught));
      }
    };
    void load();
    const timer = window.setInterval(load, 2000);
    return () => {
      cancelled = true;
      window.clearInterval(timer);
    };
  }, []);

  useEffect(() => {
    if (!selectedRunId) {
      setLog("");
      return;
    }
    let cancelled = false;
    const load = async () => {
      try {
        const next = await api.sessionLog(selectedRunId);
        if (!cancelled) setLog(next);
      } catch {
        // the log file may not exist until the game starts
      }
    };
    void load();
    // A stopped or crashed log cannot change; read it once instead of polling.
    const timer = selectedRunning ? window.setInterval(load, 1500) : null;
    return () => {
      cancelled = true;
      if (timer !== null) window.clearInterval(timer);
    };
  }, [selectedRunId, selectedRunning]);

  useEffect(() => {
    if (follow) bottomRef.current?.scrollIntoView({ block: "end" });
  }, [log, follow, selectedRunId]);

  const selected = entries?.find((entry) => entry.runId === selectedRunId) ?? null;
  const running = entries?.filter((entry) => entry.running).length ?? 0;
  const crashed =
    entries?.filter(
      (entry) =>
        !entry.running && !entry.stopped && (entry.code === null || entry.code !== 0),
    ).length ?? 0;

  return (
    <div className="flex h-screen flex-col bg-[#0A0B0F]">
      <header
        data-tauri-drag-region
        className="flex h-11 flex-none items-center gap-2 border-b border-[#1B1D26] bg-[#0E0F14] px-3"
      >
        <SquareTerminal size={14} className="flex-none text-accent" />
        <span className="text-[12.5px] font-medium text-soft" data-tauri-drag-region>
          Instances
        </span>
        <span className="text-[10.5px] text-dim">
          {running} running{crashed > 0 ? ` · ${crashed} crashed` : ""}
        </span>
        <div className="flex-1" />
        <button
          title={follow ? "Pause following the log" : "Follow the log"}
          onClick={() => setFollow((current) => !current)}
          className="rounded px-1.5 py-1 text-[10.5px] text-dim transition-colors hover:bg-[#1A1B22] hover:text-soft"
        >
          {follow ? "Following" : "Paused"}
        </button>
        <button
          title="Refresh"
          onClick={() => void api.sessionInstances().then(setEntries).catch(() => undefined)}
          className="rounded p-1.5 text-dim transition-colors hover:bg-[#1A1B22] hover:text-soft"
        >
          <RefreshCw size={12} />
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

      <div className="flex min-h-0 flex-1">
        <aside className="w-[340px] flex-none overflow-y-auto border-r border-[#1B1D26] bg-[#0D0E13] p-2">
          {entries === null ? (
            <div className="flex h-full items-center justify-center">
              {error ? (
                <p className="px-4 text-center text-[11px] text-[#FF8F88]">{error}</p>
              ) : (
                <Spinner />
              )}
            </div>
          ) : entries.length === 0 ? (
            <div className="flex h-full flex-col items-center justify-center gap-1.5 px-6 text-center">
              <SquareTerminal size={20} className="text-dim" />
              <p className="text-[12.5px] text-soft">No instances yet</p>
              <p className="text-[11px] leading-relaxed text-dim">
                Games you launch in this session appear here, including crashes.
              </p>
            </div>
          ) : (
            <div className="space-y-1">
              {entries.map((entry) => {
                const status = statusOf(entry);
                const active = entry.runId === selectedRunId;
                return (
                  <button
                    key={entry.runId}
                    onClick={() => setSelectedRunId(entry.runId)}
                    className={
                      active
                        ? "w-full rounded-lg border border-[#2E4150] bg-[#141B22] px-2.5 py-2 text-left"
                        : "w-full rounded-lg border border-transparent px-2.5 py-2 text-left transition-colors hover:bg-[#14151B]"
                    }
                  >
                    <div className="flex items-center gap-2">
                      <span className={`h-1.5 w-1.5 flex-none rounded-full ${status.dot}`} />
                      <span className="min-w-0 flex-1 truncate text-[12.5px] font-medium text-ink">
                        {entry.name}
                      </span>
                      <span className="flex-none text-[10px] text-dim">
                        {elapsed(entry.started, entry.ended)}
                      </span>
                    </div>
                    <div className="mt-0.5 flex items-center gap-1.5 pl-3.5 text-[10.5px]">
                      <span className={status.text}>{status.label}</span>
                      <span className="text-[#33363F]">•</span>
                      <span className="text-dim">
                        {entry.loader === "vanilla" ? "Vanilla" : entry.loader} {entry.minecraft}
                      </span>
                      <span className="text-[#33363F]">•</span>
                      <span className="text-dim">{clock(entry.started)}</span>
                    </div>
                  </button>
                );
              })}
            </div>
          )}
        </aside>

        <section className="flex min-w-0 flex-1 flex-col">
          {selected ? (
            <>
              <div className="flex h-10 flex-none items-center gap-2 border-b border-[#1B1D26] px-3">
                <span className={`h-1.5 w-1.5 flex-none rounded-full ${statusOf(selected).dot}`} />
                <span className="min-w-0 flex-1 truncate text-[11.5px] text-soft">
                  {selected.name} — {statusOf(selected).label}
                </span>
                <button
                  title="Open the instance folder"
                  onClick={() =>
                    void api
                      .openInstanceFolder(selected.profileId, "instance")
                      .catch(() => undefined)
                  }
                  className="rounded p-1.5 text-dim transition-colors hover:bg-[#1A1B22] hover:text-soft"
                >
                  <FolderOpen size={12} />
                </button>
              </div>
              <pre className="min-h-0 flex-1 select-text overflow-auto whitespace-pre-wrap p-3 font-mono text-[10.5px] leading-relaxed text-[#B9C4C9]">
                {log || "Waiting for the game log…"}
                <div ref={bottomRef} />
              </pre>
            </>
          ) : (
            <div className="flex h-full flex-col items-center justify-center gap-1.5 text-center">
              <SquareTerminal size={20} className="text-dim" />
              <p className="text-[12.5px] text-soft">Pick an instance</p>
              <p className="text-[11px] text-dim">Its live log appears here.</p>
            </div>
          )}
        </section>
      </div>
    </div>
  );
}
