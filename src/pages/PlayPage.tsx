import {
  ChevronRight,
  Clock,
  Download,
  Layers,
  Package,
  Palette,
  Play,
  Plus,
  Server,
  Square,
  Users,
} from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import type { Page } from "../App";
import { PlayerRig } from "../components/PlayerRig";
import { ProgressBar } from "../components/ui";
import { Select } from "../components/Select";
import { api } from "../api";
import { useActiveSkin } from "../hooks/useSkin";
import {
  activeAccount,
  formatPlaytime,
  relativeTime,
  useLauncher,
} from "../store";
import type { Session } from "../types";

/** nrc's play screen: one big player, one big button, a small rail on the right. */
export function PlayPage({
  onOpenProfile,
  onOpenAccount,
  onNavigate,
}: {
  onOpenProfile: (id: string) => void;
  onOpenAccount: () => void;
  onNavigate: (page: Page) => void;
}) {
  const profiles = useLauncher((s) => s.profiles);
  const activeProfileId = useLauncher((s) => s.activeProfile);
  const account = useLauncher(activeAccount);
  const progress = useLauncher((s) => s.progress);
  const refresh = useLauncher((s) => s.refresh);
  const toast = useLauncher((s) => s.toast);
  const clearCrashed = useLauncher((s) => s.clearCrashed);
  const servers = useLauncher((s) => s.servers);
  const statuses = useLauncher((s) => s.statuses);
  const setStatuses = useLauncher((s) => s.setStatuses);
  const sessions = useLauncher((s) => s.sessions);
  const skin = useActiveSkin();

  const [selected, setSelected] = useState<string | null>(activeProfileId);
  useEffect(() => {
    if (!selected && profiles[0]) setSelected(profiles[0].id);
  }, [profiles, selected]);

  const profile = useMemo(
    () => profiles.find((p) => p.id === selected) ?? profiles[0],
    [profiles, selected],
  );
  const current = profile ? progress[profile.id] : undefined;
  const [busy, setBusy] = useState<"launch" | "install" | null>(null);

  useEffect(() => {
    setBusy(null);
  }, [current?.done]);

  useEffect(() => {
    if (servers.length === 0) return;
    if (Object.keys(statuses).length > 0) return;
    void api
      .pingServers()
      .then(setStatuses)
      .catch(() => undefined);
  }, [servers.length, statuses, setStatuses]);

  function chooseProfile(id: string) {
    setSelected(id);
    void api.setActiveProfile(id).then(refresh);
  }

  async function launch() {
    if (!profile) return;
    if (profile.running) {
      await api.stopProfile(profile.id);
      await refresh();
      return;
    }
    setBusy("launch");
    try {
      await api.launchProfile(profile.id);
      // Only a launch that actually succeeded clears the crashed badge.
      clearCrashed(profile.id);
      await refresh();
    } catch (error) {
      toast(String(error), "error");
    } finally {
      setBusy(null);
    }
  }

  async function install() {
    if (!profile) return;
    setBusy("install");
    try {
      await api.installProfile(profile.id);
      toast(`${profile.name} is ready`, "success");
      await refresh();
    } catch (error) {
      toast(String(error), "error");
    } finally {
      setBusy(null);
    }
  }

  const recent = useMemo(
    () =>
      [...profiles]
        .sort((a, b) => (b.lastPlayed ?? b.created) - (a.lastPlayed ?? a.created))
        .slice(0, 4),
    [profiles],
  );

  const greeting = (() => {
    const hour = new Date().getHours();
    if (hour < 5) return "Playing late";
    if (hour < 12) return "Good morning";
    if (hour < 18) return "Good afternoon";
    return "Good evening";
  })();

  const enabledMods = profile?.mods.filter((mod) => mod.enabled).length ?? 0;

  return (
    <div className="flex h-full">
      <section className="relative min-w-0 flex-1 overflow-y-auto">
        <div
          className="pointer-events-none absolute inset-0"
          style={{
            background:
              "radial-gradient(55% 45% at 50% 40%, rgb(var(--accent-rgb) / 0.11), transparent 70%)",
          }}
        />
        <div
          className="pointer-events-none absolute inset-x-0 bottom-0 h-40"
          style={{
            background:
              "linear-gradient(to top, rgba(8,9,13,0.7), transparent)",
          }}
        />

        <div className="relative mx-auto flex min-h-full w-full max-w-[720px] flex-col justify-center px-8 py-5">
          <div className="mb-2 flex flex-wrap items-end justify-between gap-3">
            <div>
              <p className="text-[10px] font-medium uppercase tracking-[0.22em] text-dim">
                {greeting}
              </p>
              <button
                onClick={onOpenAccount}
                className="mt-0.5 text-left text-[20px] font-bold leading-tight text-ink transition-colors hover:text-accent"
              >
                {account?.name ?? "Add an account"}
              </button>
            </div>
            <div className="flex items-center gap-2 text-[10.5px] text-dim">
              <span className="chip !bg-[#171922]">
                {profiles.length} profile{profiles.length === 1 ? "" : "s"}
              </span>
              <span className="chip !bg-[#171922]">
                {sessions.length} session{sessions.length === 1 ? "" : "s"}
              </span>
            </div>
          </div>

          <div className="relative flex flex-col items-center">
            <div
              className="pointer-events-none absolute top-[46%] h-[150px] w-[240px] -translate-y-1/2 rounded-full"
              style={{
                background:
                  "radial-gradient(closest-side, rgb(var(--accent-rgb) / 0.16), transparent)",
                filter: "blur(6px)",
              }}
            />
            <div
              className="pointer-events-none absolute bottom-6 h-8 w-[190px] rounded-[50%]"
              style={{
                background:
                  "radial-gradient(closest-side, rgb(var(--accent-rgb) / 0.22), transparent)",
              }}
            />
            <PlayerRig skin={skin} size={238} angle={-20} className="relative" />
            {profile && (
              <div className="relative -mt-1 flex flex-wrap items-center justify-center gap-1.5">
                <span className="text-[13px] font-medium text-ink">{profile.name}</span>
                <span className="text-[11px] text-dim">
                  {profile.loader === "vanilla" ? "Vanilla" : profile.loader}{" "}
                  {profile.minecraft}
                </span>
                {profile.running && (
                  <span className="rounded bg-good/15 px-1.5 py-0.5 text-[9px] font-medium uppercase tracking-wider text-good">
                    running
                  </span>
                )}
                {!profile.installed && !profile.running && (
                  <span className="rounded bg-[#22242D] px-1.5 py-0.5 text-[9px] uppercase tracking-wider text-dim">
                    not installed
                  </span>
                )}
              </div>
            )}
          </div>

          <div className="relative mx-auto mt-3 w-[360px]">
            {profiles.length > 0 ? (
              <>
                <Select
                  value={profile?.id ?? null}
                  options={profiles.map((item) => ({
                    value: item.id,
                    label: item.name,
                    hint: `${item.loader} · ${item.minecraft} · ${item.mods.length} mods`,
                  }))}
                  onChange={chooseProfile}
                  placeholder="Pick a profile"
                  buttonClassName="h-10"
                />

                <div className="mt-2.5 flex gap-2">
                  <button
                    onClick={() => void launch()}
                    disabled={busy !== null || (current ? !current.done : false)}
                    className="group relative h-[52px] flex-1 overflow-hidden rounded-xl bg-accent text-[15px] font-bold uppercase tracking-[0.14em] transition-transform hover:brightness-110 active:scale-[0.99] disabled:opacity-60"
                    style={{
                      color: "var(--accent-ink)",
                      boxShadow: "0 6px 24px rgb(var(--accent-rgb) / 0.28)",
                    }}
                  >
                    <span className="flex items-center justify-center gap-2">
                      {profile?.running ? (
                        <>
                          <Square size={15} /> Stop
                        </>
                      ) : current && !current.done ? (
                        "Preparing…"
                      ) : (
                        <>
                          <Play size={16} fill="currentColor" /> Launch
                        </>
                      )}
                    </span>
                  </button>
                  <button
                    onClick={() => void install()}
                    disabled={busy !== null}
                    title="Download everything without launching"
                    className="flex h-[52px] w-[52px] items-center justify-center rounded-xl border border-[#2A2C36] bg-[#16171D] text-soft transition-colors hover:border-[#3A3D48] hover:text-ink disabled:opacity-50"
                  >
                    <Download size={17} />
                  </button>
                  <button
                    onClick={() => onOpenProfile(profile!.id)}
                    title="Profile settings"
                    className="flex h-[52px] w-[52px] items-center justify-center rounded-xl border border-[#2A2C36] bg-[#16171D] text-soft transition-colors hover:border-[#3A3D48] hover:text-ink"
                  >
                    <ChevronRight size={18} />
                  </button>
                </div>

                {current && !current.done && (
                  <div className="mt-3">
                    <p className="mb-1.5 truncate text-[11px] text-muted">
                      {current.message}
                    </p>
                    <ProgressBar
                      value={
                        current.current > 0 && current.total > 0
                          ? (current.current / current.total) * 100
                          : 30
                      }
                    />
                  </div>
                )}
                {current?.error && current.done && (
                  <p className="mt-3 line-clamp-3 rounded-md border border-[#5A1F22] bg-[#2B1517] px-2.5 py-1.5 text-[11px] text-[#FF8F88]">
                    {current.error}
                  </p>
                )}

                {profile && (
                  <div className="mt-3 flex items-center justify-center gap-4 text-[10.5px] text-dim">
                    <span>{enabledMods} mods on</span>
                    <span className="h-3 w-px bg-[#2A2C36]" />
                    <span>{formatPlaytime(profile.playtimeSeconds)} played</span>
                    <span className="h-3 w-px bg-[#2A2C36]" />
                    <span>{relativeTime(profile.lastPlayed)}</span>
                  </div>
                )}
              </>
            ) : (
              <button
                onClick={() => onNavigate("profiles")}
                className="flex h-[52px] w-full items-center justify-center gap-2 rounded-xl border border-dashed border-[#33363F] text-[13px] text-soft transition-colors hover:border-accent/60 hover:text-ink"
              >
                <Plus size={15} /> New profile
              </button>
            )}
          </div>

          <div className="mx-auto mt-5 grid w-full max-w-[560px] grid-cols-2 gap-2 sm:grid-cols-4">
            <QuickAction
              icon={<Palette size={14} />}
              label="Skins"
              hint="Change your look"
              onClick={() => onNavigate("skins")}
            />
            <QuickAction
              icon={<Package size={14} />}
              label="Mods"
              hint="Browse projects"
              onClick={() => onNavigate("mods")}
            />
            <QuickAction
              icon={<Layers size={14} />}
              label="Presets"
              hint="Mod sets"
              onClick={() => onNavigate("presets")}
            />
            <QuickAction
              icon={<Server size={14} />}
              label="Servers"
              hint={`${servers.length} saved`}
              onClick={() => onNavigate("servers")}
            />
          </div>
        </div>
      </section>

      <aside className="hidden w-[320px] flex-none flex-col gap-3 overflow-y-auto border-l border-[#1C1D24] p-4 lg:flex">
        <div className="rounded-xl border border-[#22242D] bg-[#12131A] p-4">
          <p className="text-[11px] uppercase tracking-[0.14em] text-muted">
            This profile
          </p>
          <div className="mt-3 grid grid-cols-2 gap-3">
            <Stat
              icon={<Clock size={11} />}
              label="Playtime"
              value={formatPlaytime(
                (profile?.playtimeSeconds ?? 0) +
                  sessions
                    .filter((s) => s.profileId === profile?.id)
                    .reduce((sum, s) => sum + s.seconds, 0),
              )}
            />
            <Stat
              icon={<Package size={11} />}
              label="Mods"
              value={String(enabledMods)}
            />
            <Stat
              icon={<Users size={11} />}
              label="Last played"
              value={relativeTime(profile?.lastPlayed ?? null)}
            />
            <Stat
              icon={<Play size={11} />}
              label="Memory"
              value={`${profile?.memoryMb ?? 0} MB`}
            />
          </div>
        </div>

        <ActivityCard sessions={sessions} />

        <div className="rounded-xl border border-[#22242D] bg-[#12131A] p-4">
          <div className="flex items-center justify-between">
            <p className="text-[11px] uppercase tracking-[0.14em] text-muted">
              Recent profiles
            </p>
            <button
              onClick={() => onNavigate("profiles")}
              className="text-[11px] text-accent hover:opacity-80"
            >
              all
            </button>
          </div>
          <div className="mt-2 space-y-0.5">
            {recent.map((item) => (
              <button
                key={item.id}
                onClick={() => chooseProfile(item.id)}
                className={`flex w-full items-center gap-2 rounded-md px-2 py-1.5 text-left transition-colors ${
                  item.id === profile?.id
                    ? "bg-[#1A1F26] text-ink"
                    : "text-soft hover:bg-[#1A1B22]"
                }`}
              >
                <span
                  className={`h-1.5 w-1.5 flex-none rounded-full ${
                    item.id === profile?.id ? "bg-accent" : "bg-[#3A3C47]"
                  }`}
                />
                <span className="min-w-0 flex-1 truncate text-[12px]">
                  {item.name}
                </span>
                <span className="text-[10px] text-dim">
                  {item.lastPlayed ? relativeTime(item.lastPlayed) : "new"}
                </span>
              </button>
            ))}
            {recent.length === 0 && (
              <p className="px-2 py-2 text-[12px] text-dim">No profiles yet.</p>
            )}
          </div>
        </div>

        <div className="rounded-xl border border-[#22242D] bg-[#12131A] p-4">
          <div className="flex items-center justify-between">
            <p className="text-[11px] uppercase tracking-[0.14em] text-muted">
              Servers
            </p>
            <button
              onClick={() => onNavigate("servers")}
              className="text-[11px] text-accent hover:opacity-80"
            >
              all
            </button>
          </div>
          <div className="mt-2 space-y-1">
            {servers.slice(0, 4).map((server) => {
              const status = statuses[server.id];
              return (
                <button
                  key={server.id}
                  onClick={() => onNavigate("servers")}
                  className="flex w-full items-center gap-2 rounded-md px-2 py-1.5 text-left transition-colors hover:bg-[#1A1B22]"
                >
                  <span
                    className={
                      status
                        ? status.online
                          ? "h-1.5 w-1.5 flex-none rounded-full bg-good"
                          : "h-1.5 w-1.5 flex-none rounded-full bg-[#FF4D4F]"
                        : "h-1.5 w-1.5 flex-none rounded-full bg-[#3A3C47]"
                    }
                  />
                  <span className="min-w-0 flex-1 truncate text-[12px] text-soft">
                    {server.name}
                  </span>
                  <span className="text-[10px] text-dim">
                    {status?.online
                      ? `${status.playersOnline}/${status.playersMax}`
                      : "—"}
                  </span>
                </button>
              );
            })}
            {servers.length === 0 && (
              <button
                onClick={() => onNavigate("servers")}
                className="flex w-full items-center gap-2 rounded-md px-2 py-2 text-left text-[12px] text-dim hover:bg-[#1A1B22] hover:text-soft"
              >
                <Server size={12} /> Add your server
              </button>
            )}
          </div>
        </div>
      </aside>
    </div>
  );
}

/** Seven days of session time. Empty days stay visible so the shape is readable. */
function ActivityCard({ sessions }: { sessions: Session[] }) {
  const days = useMemo(() => buildWeek(sessions), [sessions]);
  const max = Math.max(1, ...days.map((day) => day.seconds));
  const total = days.reduce((sum, day) => sum + day.seconds, 0);

  return (
    <div className="rounded-xl border border-[#22242D] bg-[#12131A] p-4">
      <div className="flex items-center justify-between">
        <p className="text-[11px] uppercase tracking-[0.14em] text-muted">This week</p>
        <span className="text-[10px] text-dim">{formatPlaytime(total)}</span>
      </div>
      <div className="mt-3 flex h-[64px] items-end gap-1.5">
        {days.map((day, index) => (
          <div
            key={`${day.label}-${index}`}
            className="group flex flex-1 flex-col items-center gap-1"
          >
            <div className="flex h-[46px] w-full items-end">
              <div
                className={`w-full rounded-sm transition-colors ${
                  day.seconds > 0 ? "bg-accent/65 group-hover:bg-accent" : "bg-[#23252E]"
                }`}
                style={{
                  height: `${Math.max(day.seconds > 0 ? 10 : 4, (day.seconds / max) * 100)}%`,
                }}
                title={`${day.label}: ${formatPlaytime(day.seconds)}`}
              />
            </div>
            <span className="text-[9px] text-dim">{day.label}</span>
          </div>
        ))}
      </div>
    </div>
  );
}

function buildWeek(sessions: Session[]): { label: string; seconds: number }[] {
  const labels = ["S", "M", "T", "W", "T", "F", "S"];
  const today = new Date();
  today.setHours(0, 0, 0, 0);
  const days = [] as { label: string; seconds: number }[];
  for (let index = 6; index >= 0; index -= 1) {
    const start = new Date(today);
    start.setDate(start.getDate() - index);
    const end = new Date(start);
    end.setDate(end.getDate() + 1);
    const seconds = sessions
      .filter((session) => session.started >= start.getTime() && session.started < end.getTime())
      .reduce((sum, session) => sum + session.seconds, 0);
    days.push({ label: labels[start.getDay()], seconds });
  }
  return days;
}

function QuickAction({
  icon,
  label,
  hint,
  onClick,
}: {
  icon: React.ReactNode;
  label: string;
  hint: string;
  onClick: () => void;
}) {
  return (
    <button
      onClick={onClick}
      className="group flex items-center gap-2.5 rounded-lg border border-[#22242D] bg-[#13141A]/80 px-3 py-2 text-left transition-colors hover:border-[#33363F] hover:bg-[#181A22]"
    >
      <span className="flex h-7 w-7 flex-none items-center justify-center rounded-md bg-[#1D1F27] text-accent transition-colors group-hover:bg-[#23252E]">
        {icon}
      </span>
      <span className="min-w-0">
        <span className="block truncate text-[11.5px] text-soft">{label}</span>
        <span className="block truncate text-[9.5px] text-dim">{hint}</span>
      </span>
    </button>
  );
}

function Stat({
  icon,
  label,
  value,
}: {
  icon: React.ReactNode;
  label: string;
  value: string;
}) {
  return (
    <div>
      <div className="flex items-center gap-1.5 text-[10px] uppercase tracking-wide text-dim">
        {icon}
        {label}
      </div>
      <p className="mt-0.5 truncate text-[13px] font-medium text-soft">{value}</p>
    </div>
  );
}
