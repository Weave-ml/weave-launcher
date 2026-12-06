import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { JobSnapshot, LauncherState, ModScan, Settings } from "../shared/types";
import { api } from "./api";

type View = "play" | "mods" | "settings";

const ECOSYSTEM_LABEL: Record<string, string> = {
  Fabric: "fabric",
  NeoForge: "neoforge",
  Weave: "weave",
  Unknown: "unknown",
};

function gigabytes(megabytes: number): string {
  return `${(megabytes / 1024).toFixed(megabytes % 1024 === 0 ? 0 : 1)} GB`;
}

function Icon({ name }: { name: "play" | "grid" | "sliders" | "refresh" | "alert" | "check" | "github" }) {
  const paths: Record<string, React.ReactNode> = {
    play: <path d="M8 5.5v13l11-6.5-11-6.5Z" />,
    grid: (
      <>
        <rect x="3.5" y="3.5" width="7" height="7" rx="1.6" />
        <rect x="13.5" y="3.5" width="7" height="7" rx="1.6" />
        <rect x="3.5" y="13.5" width="7" height="7" rx="1.6" />
        <rect x="13.5" y="13.5" width="7" height="7" rx="1.6" />
      </>
    ),
    sliders: (
      <>
        <path d="M4 7h9M17 7h3M4 17h3M11 17h9" />
        <circle cx="15" cy="7" r="2.2" />
        <circle cx="9" cy="17" r="2.2" />
      </>
    ),
    refresh: <path d="M20 12a8 8 0 1 1-2.3-5.6M20 4v4h-4" />,
    alert: (
      <>
        <path d="M12 3.5 21 20H3L12 3.5Z" />
        <path d="M12 9v5M12 17.2v.1" />
      </>
    ),
    check: <path d="m4.5 12.5 5 5 10-11" />,
    github: <path d="M12 2.6a9.4 9.4 0 0 0-3 18.3c.5.1.7-.2.7-.5v-1.7c-2.6.6-3.2-1.2-3.2-1.2-.4-1.1-1-1.4-1-1.4-.9-.6.1-.6.1-.6 1 .1 1.5 1 1.5 1 .9 1.5 2.3 1.1 2.8.8.1-.6.4-1.1.7-1.4-2.1-.2-4.3-1-4.3-4.6 0-1 .4-1.9 1-2.5-.1-.3-.4-1.3.1-2.7 0 0 .8-.3 2.7 1a9 9 0 0 1 5 0c1.9-1.3 2.7-1 2.7-1 .5 1.4.2 2.4.1 2.7.6.6 1 1.5 1 2.5 0 3.6-2.2 4.4-4.3 4.6.4.4.7 1 .7 2v3c0 .3.2.6.7.5A9.4 9.4 0 0 0 12 2.6Z" />,
  };
  return (
    <svg viewBox="0 0 24 24" aria-hidden="true" className="icon">
      {paths[name]}
    </svg>
  );
}

function BrandMark({ image }: { image: boolean }) {
  if (image) {
    return <img className="brand-image" src="/branding/icon.png" alt="" />;
  }
  return (
    <svg className="brand-mark" viewBox="0 0 48 48" aria-hidden="true">
      <defs>
        <linearGradient id="weaveA" x1="0" y1="0" x2="1" y2="1">
          <stop offset="0" stopColor="#a78bfa" />
          <stop offset="1" stopColor="#22d3ee" />
        </linearGradient>
      </defs>
      <path d="M8 30c6-14 12-18 18-18s10 6 14 12" stroke="url(#weaveA)" strokeWidth="4" fill="none" strokeLinecap="round" />
      <path d="M8 18c6 14 12 18 18 18s10-6 14-12" stroke="url(#weaveA)" strokeWidth="4" fill="none" strokeLinecap="round" opacity=".55" />
      <circle cx="24" cy="24" r="3.6" fill="#0b0b12" stroke="url(#weaveA)" strokeWidth="2.4" />
    </svg>
  );
}

function Badge({ kind, children }: { kind: string; children: React.ReactNode }) {
  return <span className={`badge badge-${kind}`}>{children}</span>;
}

function LogPanel({ job, logRef }: { job: JobSnapshot | null; logRef: React.RefObject<HTMLDivElement | null> }) {
  if (!job || (job.log.length === 0 && !job.running)) return null;
  return (
    <section className="panel log-panel">
      <header className="panel-header">
        <div>
          <h2>{job.running ? "Working" : job.error ? "Failed" : "Activity"}</h2>
          <p>{job.step || "Idle"}</p>
        </div>
        <span className={`status-dot ${job.running ? "is-busy" : job.error ? "is-error" : "is-ok"}`} />
      </header>
      <div className="progress-track">
        <div className={`progress-fill ${job.error ? "is-error" : ""}`} style={{ width: `${job.progress}%` }} />
      </div>
      <div className="log" ref={logRef}>
        {job.log.map((line, index) => (
          <div
            key={`${index}-${line.slice(0, 12)}`}
            className={
              line.startsWith("ERROR")
                ? "log-line log-error"
                : line.startsWith("→")
                  ? "log-line log-step"
                  : "log-line"
            }
          >
            {line}
          </div>
        ))}
      </div>
      {job.error ? <div className="alert alert-error">{job.error}</div> : null}
    </section>
  );
}

export default function App() {
  const [state, setState] = useState<LauncherState | null>(null);
  const [job, setJob] = useState<JobSnapshot | null>(null);
  const [mods, setMods] = useState<ModScan | null>(null);
  const [view, setView] = useState<View>("play");
  const [connectionError, setConnectionError] = useState<string | null>(null);
  const [actionError, setActionError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [draft, setDraft] = useState<Settings | null>(null);
  const [saved, setSaved] = useState(false);
  const logRef = useRef<HTMLDivElement | null>(null);

  const refresh = useCallback(async () => {
    try {
      const [nextState, nextJob] = await Promise.all([api.state(), api.job()]);
      setState(nextState);
      setJob(nextJob.job);
      setConnectionError(null);
      setDraft((current) => current ?? nextState.settings);
    } catch (error) {
      setConnectionError((error as Error).message);
    }
  }, []);

  useEffect(() => {
    void refresh();
    const timer = setInterval(() => void refresh(), 1200);
    return () => clearInterval(timer);
  }, [refresh]);

  useEffect(() => {
    if (view !== "mods") return;
    void api.mods().then(setMods).catch((error: Error) => setActionError(error.message));
  }, [view, job?.running]);

  useEffect(() => {
    if (logRef.current) logRef.current.scrollTop = logRef.current.scrollHeight;
  }, [job?.log.length]);

  const installed = state?.instance.installed ?? false;
  const running = job?.running ?? false;
  const maxMemory = useMemo(() => {
    if (!state) return 8192;
    return Math.min(8192, Math.max(1024, Math.floor(state.system.totalMemoryMb / 2)));
  }, [state]);

  const startInstall = async () => {
    if (!state || !draft) return;
    setBusy(true);
    setActionError(null);
    try {
      await api.install({
        mcVersion: draft.mcVersion,
        neoForgeVersion: draft.neoForgeVersion,
        downloadAssets: draft.downloadAssets,
      });
      setView("play");
    } catch (error) {
      setActionError((error as Error).message);
    } finally {
      setBusy(false);
    }
  };

  const startLaunch = async () => {
    setBusy(true);
    setActionError(null);
    try {
      await api.launch();
    } catch (error) {
      setActionError((error as Error).message);
    } finally {
      setBusy(false);
    }
  };

  const save = async () => {
    if (!draft) return;
    setBusy(true);
    setActionError(null);
    try {
      const next = await api.saveSettings(draft);
      setDraft(next);
      setSaved(true);
      setTimeout(() => setSaved(false), 1800);
    } catch (error) {
      setActionError((error as Error).message);
    } finally {
      setBusy(false);
    }
  };

  const toggle = async (file: string) => {
    try {
      await api.toggleMod(file);
      setMods(await api.mods());
    } catch (error) {
      setActionError((error as Error).message);
    }
  };

  const fabricCount = mods?.mods.filter((mod) => mod.enabled && mod.ecosystem === "Fabric").length ?? 0;
  const neoCount = mods?.mods.filter((mod) => mod.enabled && mod.ecosystem === "NeoForge").length ?? 0;
  const weaveCount = mods?.mods.filter((mod) => mod.enabled && mod.ecosystem === "Weave").length ?? 0;

  return (
    <div className="app">
      <aside className="sidebar">
        <div className="brand">
          <BrandMark image={state?.branding.icon ?? false} />
          <div>
            <div className="brand-name">Weave</div>
            <div className="brand-tag">one loader, two ecosystems</div>
          </div>
        </div>

        <nav className="nav">
          <button className={view === "play" ? "nav-item is-active" : "nav-item"} onClick={() => setView("play")}>
            <Icon name="play" /> Play
          </button>
          <button className={view === "mods" ? "nav-item is-active" : "nav-item"} onClick={() => setView("mods")}>
            <Icon name="grid" /> Mods
            {state ? <span className="nav-count">{state.instance.modsCount}</span> : null}
          </button>
          <button className={view === "settings" ? "nav-item is-active" : "nav-item"} onClick={() => setView("settings")}>
            <Icon name="sliders" /> Settings
          </button>
        </nav>

        <div className="sidebar-card">
          <div className="sidebar-card-title">Fabric runtime</div>
          <div className="sidebar-card-body">
            Milestone <strong>M2</strong>. Fabric jars are detected and listed, not loaded yet.
          </div>
        </div>

        <div className="sidebar-foot">
          <span>launcher 0.1.0</span>
          <a href="https://github.com/Weave-ml/weave-loader" target="_blank" rel="noreferrer" aria-label="GitHub">
            <Icon name="github" />
          </a>
        </div>
      </aside>

      <main className="main">
        <header className="topbar">
          <div>
            <h1>{view === "play" ? "Play" : view === "mods" ? "Mods" : "Settings"}</h1>
            <p className="muted">
              {view === "play"
                ? "Install once, then play with both ecosystems in one instance."
                : view === "mods"
                  ? "Everything currently in this instance's mods folder."
                  : "Tune the instance for your machine."}
            </p>
          </div>
          <div className="account">
            <span className="account-avatar">{(state?.settings.account.name ?? "P").slice(0, 1).toUpperCase()}</span>
            <div>
              <div className="account-name">{state?.settings.account.name ?? "Player"}</div>
              <div className="account-kind">{state?.settings.account.type === "offline" ? "offline profile" : "Microsoft"}</div>
            </div>
          </div>
        </header>

        {connectionError ? (
          <div className="alert alert-error">Launcher server unreachable: {connectionError}</div>
        ) : null}
        {actionError ? <div className="alert alert-error">{actionError}</div> : null}

        {view === "play" ? (
          <>
            <section className="hero">
              <div className="hero-glow" />
              <div className="hero-body">
                <div className="eyebrow">Weave instance</div>
                <div className="hero-title">
                  <span className="hero-version">{state?.settings.mcVersion ?? "1.21.1"}</span>
                  <span className={installed ? "pill pill-ok" : "pill"}>{installed ? "Installed" : "Not installed"}</span>
                </div>
                <div className="badges">
                  <Badge kind="mc">Minecraft {state?.settings.mcVersion ?? "1.21.1"}</Badge>
                  <Badge kind="neoforge">NeoForge {state?.settings.neoForgeVersion ?? "21.1.268"}</Badge>
                  <Badge kind="weave">Weave 0.1.0</Badge>
                </div>
                <p className="hero-copy">
                  {installed
                    ? `${state?.instance.modsCount ?? 0} mods in this instance. NeoForge mods run natively; Fabric support is the next milestone.`
                    : "Weave installs Minecraft, NeoForge and its own runtime into one instance. It downloads about 200 MB the first time."}
                </p>
                <div className="hero-actions">
                  <button
                    className="button button-primary"
                    disabled={busy || running || !installed || !state?.system.javaOk}
                    onClick={() => void startLaunch()}
                  >
                    <Icon name="play" /> Play
                  </button>
                  <button className="button button-ghost" disabled={busy || running} onClick={() => void startInstall()}>
                    {installed ? "Reinstall / repair" : "Install instance"}
                  </button>
                </div>
                {!state?.system.javaOk ? (
                  <p className="hint hint-warn">
                    Java 21 was not found. Set the Java path in Settings before installing or playing.
                  </p>
                ) : null}
              </div>
              <div className="hero-stats">
                <div className="stat">
                  <span className="stat-value">{state?.instance.modsCount ?? 0}</span>
                  <span className="stat-label">mods</span>
                </div>
                <div className="stat">
                  <span className="stat-value">{gigabytes(state?.settings.memoryMb ?? 2048)}</span>
                  <span className="stat-label">heap</span>
                </div>
                <div className="stat">
                  <span className="stat-value">{state ? gigabytes(state.system.totalMemoryMb) : "—"}</span>
                  <span className="stat-label">system RAM</span>
                </div>
                <div className="stat">
                  <span className="stat-value">{state?.system.javaVersion ?? "—"}</span>
                  <span className="stat-label">Java</span>
                </div>
              </div>
            </section>

            <div className="grid-two">
              <section className="panel">
                <header className="panel-header">
                  <div>
                    <h2>Instance</h2>
                    <p>{state?.instance.directory ?? "~/.weave/instances/main"}</p>
                  </div>
                </header>
                <dl className="kv">
                  <div><dt>main class</dt><dd>{state?.instance.profileMainClass ?? "not installed"}</dd></div>
                  <div><dt>minecraft</dt><dd>{state?.instance.minecraftVersion ?? state?.settings.mcVersion ?? "—"}</dd></div>
                  <div><dt>neoforge</dt><dd>{state?.instance.neoForgeVersion ?? state?.settings.neoForgeVersion ?? "—"}</dd></div>
                  <div><dt>java</dt><dd>{state?.system.javaPath ?? "not found"}</dd></div>
                </dl>
              </section>

              <section className="panel">
                <header className="panel-header">
                  <div>
                    <h2>Ecosystems</h2>
                    <p>What this instance can run today</p>
                  </div>
                </header>
                <div className="eco-row">
                  <Badge kind="neoforge">NeoForge</Badge>
                  <span className="eco-note">native · works</span>
                </div>
                <div className="eco-row">
                  <Badge kind="weave">Weave</Badge>
                  <span className="eco-note">native API · M1</span>
                </div>
                <div className="eco-row">
                  <Badge kind="fabric">Fabric</Badge>
                  <span className="eco-note">runtime in development · M2</span>
                </div>
              </section>
            </div>

            <LogPanel job={job} logRef={logRef} />
          </>
        ) : null}

        {view === "mods" ? (
          <>
            <section className="panel mods-toolbar">
              <div>
                <h2>Mods</h2>
                <p className="muted mono">{mods?.directory ?? "mods folder"}</p>
              </div>
              <button className="button button-ghost" onClick={() => void api.mods().then(setMods)}>
                <Icon name="refresh" /> Refresh
              </button>
            </section>

            {mods && mods.issues.length > 0 ? (
              <section className="issues">
                {mods.issues.map((issue, index) => (
                  <div key={`${issue.severity}-${index}`} className={`issue issue-${issue.severity}`}>
                    <Icon name={issue.severity === "error" ? "alert" : "check"} />
                    <span>{issue.message}</span>
                  </div>
                ))}
              </section>
            ) : null}

            {mods && mods.mods.length === 0 ? (
              <section className="panel empty">
                <h2>No mods yet</h2>
                <p>Drop Fabric or NeoForge jars into the mods folder and press Refresh. Weave reads both manifest formats.</p>
                <code className="mono">{mods.directory}</code>
              </section>
            ) : (
              <section className="panel table-panel">
                <table className="mods-table">
                  <thead>
                    <tr>
                      <th>Mod</th>
                      <th>Version</th>
                      <th>Loader</th>
                      <th>Side</th>
                      <th>Status</th>
                      <th aria-label="toggle" />
                    </tr>
                  </thead>
                  <tbody>
                    {mods?.mods.map((mod) => (
                      <tr key={mod.file} className={mod.enabled ? "" : "is-disabled"}>
                        <td>
                          <div className="mod-name">{mod.name}</div>
                          <div className="mod-id mono">{mod.id}</div>
                        </td>
                        <td className="mono">{mod.version}</td>
                        <td><Badge kind={ECOSYSTEM_LABEL[mod.ecosystem]}>{mod.ecosystem}</Badge></td>
                        <td className="mono muted">{mod.environment}</td>
                        <td>
                          {mod.problems.length > 0 ? (
                            <span className="mod-problem">{mod.problems.join(", ")}</span>
                          ) : mod.enabled ? (
                            <span className="mod-ok">ready</span>
                          ) : (
                            <span className="muted">disabled</span>
                          )}
                        </td>
                        <td>
                          <button
                            className={mod.enabled ? "switch is-on" : "switch"}
                            aria-label={`${mod.enabled ? "Disable" : "Enable"} ${mod.name}`}
                            onClick={() => void toggle(mod.file)}
                          >
                            <span />
                          </button>
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
                {mods ? (
                  <footer className="table-foot">
                    <span>{fabricCount} Fabric</span>
                    <span>{neoCount} NeoForge</span>
                    <span>{weaveCount} Weave</span>
                  </footer>
                ) : null}
              </section>
            )}
          </>
        ) : null}

        {view === "settings" && draft ? (
          <div className="grid-two settings-grid">
            <section className="panel">
              <header className="panel-header">
                <div>
                  <h2>Performance</h2>
                  <p>Your machine has {gigabytes(state?.system.totalMemoryMb ?? 0)} RAM.</p>
                </div>
              </header>

              <label className="field">
                <span className="field-label">
                  Minecraft heap <strong>{gigabytes(draft.memoryMb)}</strong>
                </span>
                <input
                  type="range"
                  min={1024}
                  max={maxMemory}
                  step={256}
                  value={draft.memoryMb}
                  onChange={(event) => setDraft({ ...draft, memoryMb: Number(event.target.value) })}
                />
                <span className="field-hint">
                  Keep this at 2–4 GB unless you know the pack needs more. Weave never offers more than half of system RAM.
                </span>
              </label>

              <label className="field">
                <span className="field-label">Java path</span>
                <input
                  value={draft.javaPath}
                  placeholder={state?.system.javaPath ?? "/usr/bin/java"}
                  onChange={(event) => setDraft({ ...draft, javaPath: event.target.value })}
                  spellCheck={false}
                />
                <span className="field-hint">Java 21 or newer. Leave empty to use JAVA_HOME or PATH.</span>
              </label>

              <label className="field">
                <span className="field-label">Offline account name</span>
                <input
                  value={draft.account.name}
                  onChange={(event) => setDraft({ ...draft, account: { ...draft.account, name: event.target.value } })}
                />
                <span className="field-hint">Microsoft sign-in requires Mojang app approval; see the launcher docs.</span>
              </label>
            </section>

            <section className="panel">
              <header className="panel-header">
                <div>
                  <h2>Instance versions</h2>
                  <p>Pinned for reproducibility.</p>
                </div>
              </header>

              <label className="field">
                <span className="field-label">Minecraft</span>
                <input value={draft.mcVersion} onChange={(event) => setDraft({ ...draft, mcVersion: event.target.value })} />
              </label>

              <label className="field">
                <span className="field-label">NeoForge</span>
                <input
                  value={draft.neoForgeVersion}
                  onChange={(event) => setDraft({ ...draft, neoForgeVersion: event.target.value })}
                />
                <span className="field-hint">Use "latest" or a build for the selected Minecraft version.</span>
              </label>

              <label className="toggle-row">
                <span>
                  <span className="field-label">Download assets</span>
                  <span className="field-hint">Sounds and languages (~600 MB). Turn off for a bare test install.</span>
                </span>
                <button
                  className={draft.downloadAssets ? "switch is-on" : "switch"}
                  onClick={() => setDraft({ ...draft, downloadAssets: !draft.downloadAssets })}
                  aria-label="Toggle asset downloads"
                >
                  <span />
                </button>
              </label>

              <div className="settings-actions">
                <button className="button button-primary" disabled={busy} onClick={() => void save()}>
                  {saved ? "Saved" : "Save settings"}
                </button>
                {saved ? <span className="saved"><Icon name="check" /> applied</span> : null}
              </div>
            </section>

            <section className="panel settings-wide">
              <header className="panel-header">
                <div>
                  <h2>System</h2>
                  <p>Reported by the launcher server.</p>
                </div>
              </header>
              <dl className="kv kv-inline">
                <div><dt>platform</dt><dd>{state?.system.platform}</dd></div>
                <div><dt>arch</dt><dd>{state?.system.arch}</dd></div>
                <div><dt>cpus</dt><dd>{state?.system.cpus}</dd></div>
                <div><dt>free RAM</dt><dd>{gigabytes(state?.system.freeMemoryMb ?? 0)}</dd></div>
                <div><dt>data dir</dt><dd>{state?.instance.directory.replace(/\/instances\/[^/]+$/, "")}</dd></div>
              </dl>
            </section>
          </div>
        ) : null}
      </main>
    </div>
  );
}
