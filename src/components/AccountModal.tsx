import { useEffect, useRef, useState } from "react";
import { Check, Copy, ExternalLink, LogOut, Plus, UserRound } from "lucide-react";
import { api } from "../api";
import { copyText } from "../lib/clipboard";
import { usePresence } from "../lib/presence";
import { useLauncher } from "../store";
import type { DeviceStart } from "../types";
import { Badge, Button, Field, Modal } from "./ui";

export function AccountModal({ open, onClose }: { open: boolean; onClose: () => void }) {
  const accounts = useLauncher((s) => s.accounts);
  const activeAccount = useLauncher((s) => s.activeAccount);
  const refresh = useLauncher((s) => s.refresh);
  const toast = useLauncher((s) => s.toast);

  const [offlineName, setOfflineName] = useState("");
  const [device, setDevice] = useState<DeviceStart | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [copied, setCopied] = useState(false);
  const cancelled = useRef(false);

  usePresence(
    "Linking an account",
    device ? "Waiting for Microsoft sign-in" : "Microsoft or an offline account",
    open,
  );

  useEffect(() => {
    if (!open) {
      cancelled.current = true;
      setDevice(null);
      setError(null);
      setBusy(false);
      setCopied(false);
    } else {
      cancelled.current = false;
    }
  }, [open]);

  useEffect(() => {
    if (!device) return;
    let timer: number | undefined;
    const poll = async () => {
      try {
        const account = await api.msaPoll(device.deviceCode);
        if (cancelled.current) return;
        if (account) {
          toast(`Signed in as ${account.name}`, "success");
          setDevice(null);
          await refresh();
          return;
        }
        timer = window.setTimeout(poll, Math.max(5, device.interval) * 1000);
      } catch (err) {
        if (cancelled.current) return;
        setError(String(err));
        setDevice(null);
      }
    };
    timer = window.setTimeout(poll, 2500);
    return () => window.clearTimeout(timer);
  }, [device, refresh, toast]);

  async function startMicrosoft() {
    setBusy(true);
    setError(null);
    try {
      const start = await api.msaBegin();
      setDevice(start);
    } catch (err) {
      setError(String(err));
    } finally {
      setBusy(false);
    }
  }

  async function addOffline() {
    if (!offlineName.trim()) return;
    setBusy(true);
    setError(null);
    try {
      const account = await api.addOfflineAccount(offlineName.trim());
      toast(`Added offline account ${account.name}`, "success");
      setOfflineName("");
      await refresh();
    } catch (err) {
      setError(String(err));
    } finally {
      setBusy(false);
    }
  }

  return (
    <Modal open={open} onClose={onClose} title="Accounts" width={560}>
      <div className="space-y-4">
        <div className="space-y-2">
          {accounts.length === 0 && (
            <p className="rounded-lg border border-dashed border-[#2F313B] px-3 py-4 text-center text-[12px] text-dim">
              No account yet. Sign in with Microsoft for online servers, or add an offline account.
            </p>
          )}
          {accounts.map((account) => (
            <div
              key={account.id}
              className="flex items-center gap-3 rounded-lg border border-[#22232C] bg-[#13141A] px-3 py-2.5"
            >
              <span className="flex h-8 w-8 items-center justify-center rounded-md bg-[#22232C] text-[11px] font-bold text-soft">
                {account.name.slice(0, 2).toUpperCase()}
              </span>
              <div className="min-w-0 flex-1">
                <div className="flex items-center gap-2">
                  <span className="truncate text-[13px] text-ink">{account.name}</span>
                  {activeAccount === account.id && <Badge tone="accent">active</Badge>}
                  {account.expired && <Badge tone="gold">session expired</Badge>}
                </div>
                <span className="text-[11px] text-dim">
                  {account.kind === "msa" ? "Microsoft" : "Offline"} · {account.uuid.slice(0, 8)}
                </span>
              </div>
              {activeAccount !== account.id && (
                <Button
                  variant="ghost"
                  onClick={async () => {
                    await api.setActiveAccount(account.id);
                    await refresh();
                  }}
                >
                  Use
                </Button>
              )}
              <button
                className="rounded-md p-1.5 text-dim transition-colors hover:bg-[#2B1517] hover:text-[#FF8F88]"
                title="Remove account"
                onClick={async () => {
                  await api.removeAccount(account.id);
                  await refresh();
                }}
              >
                <LogOut size={14} />
              </button>
            </div>
          ))}
        </div>

        <div className="rounded-lg border border-[#22232C] p-3">
          <div className="mb-2 flex items-center gap-2">
            <UserRound size={14} className="text-accent" />
            <span className="text-[13px] font-medium text-ink">Microsoft account</span>
          </div>
          {device ? (
            <div className="space-y-2">
              <p className="text-[12px] leading-relaxed text-soft">
                Open the page below and enter this code:
              </p>
              <div className="flex flex-wrap items-center gap-2">
                <code className="select-text rounded-md bg-[#0C0D12] px-3 py-1.5 text-[18px] font-bold tracking-[0.18em] text-accent">
                  {device.userCode}
                </code>
                <Button
                  variant={copied ? "secondary" : "primary"}
                  onClick={async () => {
                    const ok = await copyText(device.userCode);
                    setCopied(ok);
                    if (ok) {
                      toast("Code copied to the clipboard", "success");
                      window.setTimeout(() => setCopied(false), 2200);
                    } else {
                      toast("Could not copy — select the code and copy it manually", "error");
                    }
                  }}
                >
                  {copied ? <Check size={13} /> : <Copy size={13} />}
                  {copied ? "Copied" : "Copy code"}
                </Button>
                <Button variant="ghost" onClick={() => void api.openUrl(device.verificationUri)}>
                  <ExternalLink size={13} /> Open page
                </Button>
              </div>
              <p className="text-[11px] text-dim">
                Waiting for sign-in… this window updates automatically.
              </p>
            </div>
          ) : (
            <Button variant="primary" loading={busy} onClick={() => void startMicrosoft()}>
              Sign in with Microsoft
            </Button>
          )}
        </div>

        <div className="rounded-lg border border-[#22232C] p-3">
          <div className="mb-2 flex items-center gap-2">
            <Plus size={14} className="text-accent" />
            <span className="text-[13px] font-medium text-ink">Offline account</span>
          </div>
          <div className="flex items-end gap-2">
            <Field label="Username" className="flex-1">
              <input
                className="input"
                value={offlineName}
                maxLength={16}
                placeholder="3-16 characters"
                onChange={(event) => setOfflineName(event.target.value)}
                onKeyDown={(event) => {
                  if (event.key === "Enter") void addOffline();
                }}
              />
            </Field>
            <Button variant="secondary" loading={busy} onClick={() => void addOffline()}>
              Add
            </Button>
          </div>
        </div>

        {error && (
          <p className="rounded-md border border-[#5A1F22] bg-[#2B1517] px-3 py-2 text-[12px] text-[#FF8F88]">
            {error}
          </p>
        )}
      </div>
    </Modal>
  );
}
