import { CheckCircle2, RefreshCw, ShieldAlert, Wrench, XCircle } from "lucide-react";
import { useEffect, useState } from "react";
import { api } from "../api";
import { usePresence } from "../lib/presence";
import { useLauncher } from "../store";
import type { PreflightEvent, PreflightReport } from "../types";
import { Badge, Button, Modal, Spinner } from "./ui";

/**
 * Compatibility report. It opens from the launch notice, from the profile
 * header and from the profile settings; it never blocks a launch.
 */
export function PreflightDialog({
  info,
  onClose,
  onRefresh,
}: {
  info: PreflightEvent | null;
  onClose: () => void;
  onRefresh: () => Promise<void>;
}) {
  const toast = useLauncher((state) => state.toast);
  const progressMap = useLauncher((state) => state.progress);
  const installing = info
    ? Boolean(progressMap[info.profileId] && !progressMap[info.profileId].done)
    : false;
  const [report, setReport] = useState<PreflightReport | null>(info?.report ?? null);
  const [checking, setChecking] = useState(false);
  const [fixing, setFixing] = useState<string | null>(null);

  usePresence(
    "Fixing mod problems",
    report ? `${report.errors} errors · ${report.warnings} warnings` : "",
    Boolean(info),
  );

  useEffect(() => {
    setReport(info?.report ?? null);
  }, [info?.profileId, info?.report]);

  if (!info) return null;

  async function check() {
    if (!info) return;
    setChecking(true);
    try {
      setReport(await api.preflightProfile(info.profileId));
    } catch (error) {
      toast(String(error), "error");
    } finally {
      setChecking(false);
    }
  }

  async function fix(issueId: string) {
    if (!info) return;
    setFixing(issueId);
    try {
      const next = await api.fixPreflight(info.profileId, issueId);
      setReport(next);
      await onRefresh();
      toast(next.errors === 0 ? "All compatibility problems fixed" : "Problem fixed", "success");
    } catch (error) {
      toast(String(error), "error");
    } finally {
      setFixing(null);
    }
  }

  const issues = report?.issues ?? [];
  return (
    <Modal open onClose={onClose} title="Compatibility check" width={760}>
      <div className="space-y-3">
        <div className="flex items-start gap-3 rounded-xl border border-[#5A1F22] bg-[#2B1517] px-4 py-3">
          <span className="mt-0.5 flex h-9 w-9 flex-none items-center justify-center rounded-lg bg-[#5A1F22] text-[#FFB4AE]">
            {report && report.errors === 0 ? (
              <CheckCircle2 size={19} />
            ) : (
              <ShieldAlert size={19} />
            )}
          </span>
          <div className="min-w-0 flex-1">
            <p className="text-[14px] font-medium text-[#FFD7D3]">
              {report?.summary ?? "Checking the installed jars…"}
            </p>
            <p className="mt-0.5 text-[11.5px] text-[#E9A39E]">
              {info.blocking === false
                ? "Informational only — launching is never stopped by this check. Fix these if the game crashes or behaves oddly."
                : "Read from the jars themselves: loader, Minecraft version, required dependencies and declared conflicts."}
            </p>
          </div>
          {report && (
            <div className="flex flex-none gap-1.5">
              <Badge tone={report.errors ? "bad" : "good"}>{report.errors} errors</Badge>
              <Badge tone={report.warnings ? "gold" : "default"}>
                {report.warnings} warnings
              </Badge>
            </div>
          )}
        </div>

        {report === null ? (
          <div className="flex justify-center py-10">
            <Spinner size={22} />
          </div>
        ) : issues.length === 0 ? (
          <div className="rounded-lg border border-[#1E4030] bg-[#10241A] px-4 py-8 text-center">
            <CheckCircle2 size={26} className="mx-auto mb-2 text-good" />
            <p className="text-[13px] text-soft">This profile looks launch-ready.</p>
          </div>
        ) : (
          <div className="max-h-[360px] space-y-1.5 overflow-y-auto">
            {issues.map((issue) => (
              <div
                key={issue.id}
                className="flex items-start gap-3 rounded-lg border border-[#24262F] bg-[#12131A] px-3 py-2.5"
              >
                <span className="mt-0.5 flex-none">
                  {issue.severity === "error" ? (
                    <XCircle size={15} className="text-[#FF8F88]" />
                  ) : (
                    <ShieldAlert size={15} className="text-gold" />
                  )}
                </span>
                <div className="min-w-0 flex-1">
                  <p className="text-[12.5px] text-ink">{issue.title}</p>
                  <p className="mt-0.5 text-[11px] leading-relaxed text-dim">{issue.detail}</p>
                </div>
                {issue.fix && (
                  <Button
                    variant="primary"
                    className="!h-7 flex-none !px-2 !text-[11px]"
                    loading={fixing === issue.id}
                    disabled={installing}
                    onClick={() => void fix(issue.id)}
                  >
                    <Wrench size={11} /> {issue.fix.label}
                  </Button>
                )}
              </div>
            ))}
          </div>
        )}

        <div className="flex items-center justify-between border-t border-[#22232C] pt-3">
          <span className="text-[11px] text-dim">
            {installing
              ? "Wait for the profile to finish installing before changing jars."
              : "Fixes are applied to the profile and snapshotted first."}
          </span>
          <div className="flex gap-2">
            <Button variant="secondary" loading={checking} onClick={() => void check()}>
              <RefreshCw size={13} /> Check again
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
