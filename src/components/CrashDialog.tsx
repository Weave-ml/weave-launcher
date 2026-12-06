import { Bug, Clipboard, FileText, TriangleAlert, Upload } from "lucide-react";
import { useState } from "react";
import { api } from "../api";
import { copyText } from "../lib/clipboard";
import { usePresence } from "../lib/presence";
import { useLauncher } from "../store";
import type { CrashInfo } from "../types";
import { Button, Modal } from "./ui";

/**
 * The crash dialog nrc puts in your face. A toast is too easy to miss, and a
 * Minecraft crash is exactly the moment the launcher should explain itself.
 */
export function CrashDialog({ info, onClose }: { info: CrashInfo | null; onClose: () => void }) {
  const toast = useLauncher((state) => state.toast);
  const [uploading, setUploading] = useState(false);
  usePresence(
    "Reading a crash report",
    info ? `${info.name}${info.code !== null ? ` · exit ${info.code}` : ""}` : "",
    Boolean(info),
  );
  if (!info) return null;

  async function upload() {
    setUploading(true);
    try {
      const url = await api.uploadLog(info!.profileId, info!.runId ?? undefined);
      toast("Log uploaded to mclo.gs", "success");
      await api.openUrl(url);
    } catch (error) {
      toast(String(error), "error");
    } finally {
      setUploading(false);
    }
  }

  async function copy() {
    const text = [
      `${info!.name} crashed (exit ${info!.code ?? "unknown"})`,
      info!.reason,
      ...(info!.details.length ? ["", ...info!.details] : []),
      "",
      info!.logTail || "(no log output)",
      "",
      "---",
      "Report this crash to Weave, not the mod author:",
      "https://github.com/Weave-ml/weave-loader/issues/new?template=crash-report.yml",
      "Weave is the loader running this pack. Include this log and the mod list.",
      "Remove Weave to check whether the same crash happens without it.",
    ].join("\n");
    const ok = await copyText(text);
    toast(ok ? "Crash details copied" : "Could not copy — select the log and copy it", ok ? "success" : "error");
  }

  return (
    <Modal open onClose={onClose} title={`${info.name} crashed`} width={840}>
      <div className="space-y-3.5">
        <div className="flex items-start gap-3 rounded-xl border border-[#5A1F22] bg-[#2B1517] px-4 py-3">
          <span className="mt-0.5 flex h-9 w-9 flex-none items-center justify-center rounded-lg bg-[#5A1F22] text-[#FFB4AE]">
            <TriangleAlert size={19} />
          </span>
          <div className="min-w-0 flex-1">
            <p className="text-[14.5px] font-medium text-[#FFD7D3]">{info.reason}</p>
            <p className="mt-0.5 text-[11.5px] text-[#E9A39E]">
              {info.name}
              {info.code !== null ? ` · exit code ${info.code}` : ""}
            </p>
          </div>
        </div>

        <div className="flex items-start gap-3 rounded-xl border border-[#2A3C3A] bg-[#101A19] px-4 py-3">
          <span className="mt-0.5 flex h-9 w-9 flex-none items-center justify-center rounded-lg bg-[#1B2F2C] text-[#9FE8D8]">
            <Bug size={18} />
          </span>
          <div className="min-w-0 flex-1">
            <p className="text-[13px] font-medium text-[#CFF5EC]">
              Report this to Weave, not the mod author
            </p>
            <p className="mt-0.5 text-[11.5px] leading-relaxed text-[#9FC4BC]">
              Weave is the loader that runs this pack. A crash here is usually a loader,
              bridge or mod-interaction bug, so send the report to Weave first. If it still
              happens with Weave removed, then it belongs to the mod.
            </p>
            <button
              onClick={() =>
                void api.openUrl(
                  "https://github.com/Weave-ml/weave-loader/issues/new?template=crash-report.yml",
                )
              }
              className="mt-2 rounded-md border border-[#2F5A52] bg-[#172825] px-2.5 py-1.5 text-[11px] text-[#BFF0E5] transition-colors hover:border-[#3E7A6E] hover:bg-[#1D322E]"
            >
              Open a Weave crash report
            </button>
          </div>
        </div>

        {info.details.length > 0 && (
          <ul className="space-y-1.5 rounded-lg border border-[#2A2C36] bg-[#12131A] px-3.5 py-3">
            {info.details.map((line, index) => (
              <li key={`${index}-${line}`} className="flex gap-2 text-[12px] leading-relaxed text-soft">
                <span className="mt-[7px] h-1 w-1 flex-none rounded-full bg-[#FF8F88]" />
                <span className="min-w-0 select-text break-words">{line}</span>
              </li>
            ))}
          </ul>
        )}

        <div>
          <div className="mb-1.5 flex items-center justify-between">
            <p className="text-[10.5px] uppercase tracking-[0.14em] text-muted">Last log output</p>
            {info.crashReport && (
              <span className="text-[10.5px] text-dim">A crash report was saved in crash-reports</span>
            )}
          </div>
          <pre className="max-h-[250px] select-text overflow-auto whitespace-pre-wrap rounded-lg border border-[#22242D] bg-[#0A0B0F] p-3 font-mono text-[10.5px] leading-relaxed text-[#B9C4C9]">
            {info.logTail || "No log output was written before the game closed."}
          </pre>
        </div>

        <div className="flex items-center justify-between gap-3 border-t border-[#22232C] pt-3">
          <span className="text-[11px] leading-relaxed text-dim">
            The full log stays in this profile's logs folder.
          </span>
          <div className="flex flex-none items-center gap-2">
            <Button variant="secondary" loading={uploading} onClick={() => void upload()}>
              <Upload size={13} /> Upload to mclo.gs
            </Button>
            <Button variant="secondary" onClick={() => void copy()}>
              <Clipboard size={13} /> Copy details
            </Button>
            <Button
              variant="secondary"
              onClick={() =>
                void api.openLogWindow(info.profileId).catch((error) => toast(String(error), "error"))
              }
            >
              <FileText size={13} /> Open full log
            </Button>
            <Button variant="primary" onClick={onClose}>
              Close
            </Button>
          </div>
        </div>
      </div>
    </Modal>
  );
}
