import { Play, Plus, RefreshCw, Server, Trash2 } from "lucide-react";
import { useEffect, useState } from "react";
import { api } from "../api";
import { Badge, Button, Card, EmptyState, Field, Modal, SectionHeader, Spinner } from "../components/ui";
import { useLauncher } from "../store";

export function ServersPage({ onOpenProfile }: { onOpenProfile: (id: string) => void }) {
  const servers = useLauncher((s) => s.servers);
  const profiles = useLauncher((s) => s.profiles);
  const activeProfileId = useLauncher((s) => s.activeProfile);
  const statuses = useLauncher((s) => s.statuses);
  const setStatuses = useLauncher((s) => s.setStatuses);
  const refresh = useLauncher((s) => s.refresh);
  const toast = useLauncher((s) => s.toast);
  const clearCrashed = useLauncher((s) => s.clearCrashed);

  const [open, setOpen] = useState(false);
  const [name, setName] = useState("");
  const [address, setAddress] = useState("");
  const [pinging, setPinging] = useState(false);
  const [joining, setJoining] = useState<string | null>(null);

  const target = profiles.find((p) => p.id === activeProfileId) ?? profiles[0];

  async function pingAll() {
    if (servers.length === 0) return;
    setPinging(true);
    try {
      const results = await api.pingServers();
      setStatuses(results);
    } catch (error) {
      toast(String(error), "error");
    } finally {
      setPinging(false);
    }
  }

  useEffect(() => {
    void pingAll();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [servers.length]);

  async function join(serverAddress: string) {
    if (!target) {
      toast("Create a profile first", "error");
      return;
    }
    setJoining(serverAddress);
    try {
      await api.launchProfile(target.id, serverAddress);
      clearCrashed(target.id);
      toast(`Joining ${serverAddress}`, "success");
      await refresh();
    } catch (error) {
      toast(String(error), "error");
    } finally {
      setJoining(null);
    }
  }

  return (
    <div className="mx-auto max-w-[1120px]">
      <SectionHeader
        title="Servers"
        subtitle={
          target
            ? `Joining launches "${target.name}" straight into the server.`
            : "Create a profile to enable one-click join."
        }
        action={
          <div className="flex gap-2">
            <Button variant="secondary" loading={pinging} onClick={() => void pingAll()}>
              <RefreshCw size={14} /> Refresh
            </Button>
            <Button variant="primary" onClick={() => setOpen(true)}>
              <Plus size={15} /> Add server
            </Button>
          </div>
        }
      />

      {servers.length === 0 ? (
        <EmptyState
          icon={<Server size={22} />}
          title="No servers yet"
          body="Add a server to see live player counts, MOTD and ping, and to join it in one click."
          action={
            <Button variant="primary" onClick={() => setOpen(true)}>
              Add your first server
            </Button>
          }
        />
      ) : (
        <div className="space-y-2">
          {servers.map((server) => {
            const status = statuses[server.id];
            return (
              <Card key={server.id} className="flex items-center gap-3 p-3">
                <div className="relative flex h-11 w-11 flex-none items-center justify-center overflow-hidden rounded-lg bg-[#22232C]">
                  {status?.favicon ? (
                    <img src={status.favicon} alt="" className="pixel h-11 w-11" />
                  ) : (
                    <Server size={17} className="text-dim" />
                  )}
                </div>
                <div className="min-w-0 flex-1">
                  <div className="flex items-center gap-2">
                    <p className="truncate text-[13px] font-medium text-ink">{server.name}</p>
                    {status ? (
                      status.online ? (
                        <Badge tone="good">
                          {status.playersOnline}/{status.playersMax}
                        </Badge>
                      ) : (
                        <Badge tone="bad">offline</Badge>
                      )
                    ) : (
                      <span className="text-[10px] text-dim">…</span>
                    )}
                    {status?.online && (
                      <span className="text-[10px] text-dim">
                        {status.latencyMs}ms · {status.version}
                      </span>
                    )}
                  </div>
                  <p className="truncate text-[11px] text-dim">{server.address}</p>
                  {status?.motd && (
                    <p className="mt-0.5 line-clamp-1 text-[11px] text-muted">{status.motd}</p>
                  )}
                  {status?.error && (
                    <p className="mt-0.5 line-clamp-1 text-[11px] text-[#FF8F88]">{status.error}</p>
                  )}
                </div>
                <Button
                  variant="primary"
                  className="h-8 px-2.5 text-[11px]"
                  loading={joining === server.address}
                  disabled={!target}
                  onClick={() => void join(server.address)}
                >
                  <Play size={12} fill="currentColor" /> Join
                </Button>
                <button
                  className="rounded-md p-1.5 text-dim transition-colors hover:bg-[#2B1517] hover:text-[#FF8F88]"
                  onClick={async () => {
                    await api.removeServer(server.id);
                    await refresh();
                  }}
                >
                  <Trash2 size={14} />
                </button>
              </Card>
            );
          })}
        </div>
      )}

      {pinging && servers.length > 0 && (
        <div className="mt-3 flex items-center gap-2 text-[11px] text-dim">
          <Spinner size={12} /> pinging servers…
        </div>
      )}

      <Modal open={open} onClose={() => setOpen(false)} title="Add server" width={460}>
        <div className="space-y-3">
          <Field label="Name">
            <input
              className="input"
              value={name}
              placeholder="My SMP"
              onChange={(event) => setName(event.target.value)}
              autoFocus
            />
          </Field>
          <Field label="Address" hint="SRV records are resolved automatically, e.g. play.example.net">
            <input
              className="input"
              value={address}
              placeholder="play.example.net:25565"
              onChange={(event) => setAddress(event.target.value)}
            />
          </Field>
          <div className="flex justify-end gap-2 pt-1">
            <Button variant="ghost" onClick={() => setOpen(false)}>
              Cancel
            </Button>
            <Button
              variant="primary"
              onClick={async () => {
                if (!address.trim()) return;
                await api.addServer(name, address);
                setName("");
                setAddress("");
                setOpen(false);
                await refresh();
              }}
            >
              Add
            </Button>
          </div>
        </div>
      </Modal>

      {target && (
        <button
          onClick={() => onOpenProfile(target.id)}
          className="mt-4 text-[11px] text-dim hover:text-accent"
        >
          target profile: {target.name} ({target.loader} {target.minecraft}) →
        </button>
      )}
    </div>
  );
}
