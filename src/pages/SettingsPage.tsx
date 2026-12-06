import {
  Check,
  Copy,
  Cpu,
  Gamepad2,
  KeyRound,
  Palette,
  Plug,
  RefreshCw,
  Save,
  ServerCog,
} from "lucide-react";
import { useEffect, useState } from "react";
import { api } from "../api";
import { Slider } from "../components/Slider";
import { Badge, Button, Card, Field, SectionHeader, Toggle } from "../components/ui";
import { copyText } from "../lib/clipboard";
import {
  ACCENT_PRESETS,
  applyAccent,
  DEFAULT_ACCENT,
  normalizeAccent,
} from "../lib/accent";
import { usePresence } from "../lib/presence";
import { useLauncher } from "../store";
import type { McpStatus, Settings, SystemMemory } from "../types";

export function SettingsPage() {
  const settings = useLauncher((s) => s.settings);
  const dataDir = useLauncher((s) => s.dataDir);
  const refresh = useLauncher((s) => s.refresh);
  const toast = useLauncher((s) => s.toast);

  const [draft, setDraft] = useState<Settings>(settings);
  const [java, setJava] = useState<string | null>(null);
  const [mcp, setMcp] = useState<McpStatus | null>(null);
  const [memory, setMemory] = useState<SystemMemory | null>(null);
  const [cfCheck, setCfCheck] = useState<string | null>(null);
  const [checkingCf, setCheckingCf] = useState(false);
  const [copied, setCopied] = useState<"config" | "instructions" | null>(null);
  const [saving, setSaving] = useState(false);
  // nrc keeps its settings in tabs; keep the same shape instead of one long page.
  const [tab, setTab] = useState<
    "game" | "appearance" | "curseforge" | "mcp" | "data"
  >("game");

  usePresence(
    "In settings",
    {
      game: "Game settings",
      appearance: "Appearance",
      curseforge: "CurseForge key",
      mcp: "MCP server",
      data: "Launcher data",
    }[tab],
  );

  useEffect(() => {
    setDraft(settings);
  }, [settings]);

  // Preview a valid colour as it is typed; an incomplete hex keeps the current one.
  const typedAccent = normalizeAccent(draft.accentColor);
  useEffect(() => {
    if (typedAccent) applyAccent(typedAccent);
  }, [typedAccent]);

  useEffect(() => {
    void api.javaStatus().then(setJava).catch(() => setJava(null));
    void api.mcpStatus().then(setMcp).catch(() => setMcp(null));
    void api.systemMemory().then(setMemory).catch(() => setMemory(null));
  }, []);

  async function save() {
    setSaving(true);
    const next: Settings = {
      ...draft,
      accentColor: normalizeAccent(draft.accentColor) ?? DEFAULT_ACCENT,
    };
    try {
      await api.saveSettings(next);
      applyAccent(next.accentColor);
      await refresh();
      toast("Settings saved", "success");
    } catch (error) {
      toast(String(error), "error");
    } finally {
      setSaving(false);
    }
  }

  async function copy(kind: "config" | "instructions") {
    try {
      const text =
        kind === "config"
          ? JSON.stringify(
              {
                mcpServers: {
                  "weave-launcher": {
                    type: "http",
                    url: mcpUrl,
                    headers: { Authorization: `Bearer ${draft.mcpToken}` },
                  },
                },
              },
              null,
              2,
            )
          : await api.mcpInstructions();
      if (!(await copyText(text))) throw new Error("Could not copy to the clipboard");
      setCopied(kind);
      window.setTimeout(() => setCopied(null), 1800);
    } catch (error) {
      toast(String(error), "error");
    }
  }

  const mcpUrl = `http://127.0.0.1:${draft.mcpPort}/mcp`;
  const maxMemory = memory?.maxMb ?? 16384;

  return (
    <div className="mx-auto max-w-[900px] px-6 py-6">
      <SectionHeader
        title="Settings"
        subtitle="Memory and concurrency defaults apply to new profiles; existing ones keep their own."
      />

      <div className="mb-4 flex flex-wrap items-center gap-1 rounded-lg border border-[#24262F] bg-[#13141A] p-0.5">
        {(
          [
            { id: "game", label: "Game" },
            { id: "appearance", label: "Appearance" },
            { id: "curseforge", label: "CurseForge" },
            { id: "mcp", label: "MCP server" },
            { id: "data", label: "Data" },
          ] as const
        ).map((entry) => (
          <button
            key={entry.id}
            onClick={() => setTab(entry.id)}
            className={`rounded-md px-3 py-1.5 text-[11.5px] transition-colors ${
              tab === entry.id ? "bg-[#22242D] text-ink" : "text-dim hover:text-soft"
            }`}
          >
            {entry.label}
          </button>
        ))}
      </div>

      <div className="space-y-4">
        {tab === "game" && (
        <Card className="p-4">
          <div className="mb-4 flex items-center gap-2">
            <Cpu size={14} className="text-accent" />
            <h2 className="text-[13px] font-medium text-ink">Game</h2>
            {memory && (
              <span className="text-[11px] text-dim">
                {memory.totalMb / 1024 >= 1
                  ? `${(memory.totalMb / 1024).toFixed(1)} GB installed`
                  : `${memory.totalMb} MB installed`}
                {" · "}
                {memory.availableMb} MB free
              </span>
            )}
          </div>

          <div className="space-y-4">
            <Field
              label="Default memory"
              hint={`Recommended for this machine: ${memory?.recommendedMb ?? 4096} MB. Never set it above ${maxMemory} MB — the OS needs the rest.`}
            >
              <Slider
                value={draft.memoryMb}
                onChange={(value) => setDraft({ ...draft, memoryMb: value })}
                min={1024}
                max={maxMemory}
                step={512}
                format={(value) =>
                  value >= 1024 ? `${(value / 1024).toFixed(1)} GB` : `${value} MB`
                }
              />
            </Field>

            <Field
              label="Download concurrency"
              hint="Parallel downloads. 3–6 is plenty; lower it if your connection or CPU struggles."
            >
              <Slider
                value={draft.downloadConcurrency}
                onChange={(value) =>
                  setDraft({ ...draft, downloadConcurrency: value })
                }
                min={1}
                max={12}
                format={(value) => `${value} at a time`}
              />
            </Field>

            <Field
              label="Java path"
              hint={java ? `Detected: ${java}` : "No Java found on PATH; a JRE is downloaded per Minecraft version when needed."}
            >
              <input
                className="input font-mono text-[12px]"
                placeholder="auto-detect"
                value={draft.javaPath ?? ""}
                onChange={(event) =>
                  setDraft({ ...draft, javaPath: event.target.value || null })
                }
              />
            </Field>

            <Toggle
              checked={draft.closeOnLaunch}
              onChange={(value) => setDraft({ ...draft, closeOnLaunch: value })}
              label="Minimize the launcher after launch"
            />

            <div className="border-t border-[#22232C] pt-3">
              <Toggle
                checked={draft.developerMode}
                onChange={(value) => setDraft({ ...draft, developerMode: value })}
                label="Developer mode"
              />
              <p className="mt-1.5 text-[11px] leading-relaxed text-dim">
                Shows the version picker and remove button on preset mods. Preset
                builds are pinned because they are tested together.
              </p>
            </div>

            <div className="border-t border-[#22232C] pt-3">
              <div className="mb-2 flex items-center gap-2">
                <Gamepad2 size={14} className="text-accent" />
                <span className="text-[13px] font-medium text-ink">
                  Discord Rich Presence
                </span>
              </div>
              <Toggle
                checked={draft.discordPresence}
                onChange={(value) =>
                  setDraft({ ...draft, discordPresence: value })
                }
                label="Show what I'm doing on Discord"
              />
              <p className="mt-1.5 text-[11px] leading-relaxed text-dim">
                Uses the launcher's built-in app id: no setup needed. Your Discord
                profile shows browsing mods, looking at a mod, creating a profile,
                or the profile you are playing. Turn it off to keep your status
                private. Save to apply it.
              </p>
            </div>
          </div>
        </Card>
        )}

        {tab === "appearance" && (
        <Card className="p-4">
          <div className="mb-3 flex items-center gap-2">
            <Palette size={14} className="text-accent" />
            <h2 className="text-[13px] font-medium text-ink">Accent colour</h2>
          </div>
          <p className="mb-4 text-[12px] leading-relaxed text-soft">
            Colours the launch button, highlights, sliders and the player glow. The
            rest of the launcher stays Lunar dark.
          </p>

          <div className="flex flex-wrap gap-2">
            {ACCENT_PRESETS.map((preset) => {
              const selected = (typedAccent ?? "") === preset.value;
              return (
                <button
                  key={preset.value}
                  title={preset.name}
                  onClick={() => setDraft({ ...draft, accentColor: preset.value })}
                  className={`flex items-center gap-2 rounded-lg border px-2.5 py-1.5 text-[11px] transition-colors ${
                    selected
                      ? "border-soft/60 bg-[#22232C] text-ink"
                      : "border-[#2A2C36] text-muted hover:border-[#3A3C47] hover:text-soft"
                  }`}
                >
                  <span
                    className="h-4 w-4 rounded-full border border-white/20"
                    style={{ background: preset.value }}
                  />
                  {preset.name}
                </button>
              );
            })}
          </div>

          <div className="mt-4 flex flex-wrap items-center gap-2">
            <input
              type="color"
              value={normalizeAccent(draft.accentColor) ?? DEFAULT_ACCENT}
              onChange={(event) =>
                setDraft({ ...draft, accentColor: event.target.value.toUpperCase() })
              }
              className="h-9 w-12 cursor-pointer rounded-md border border-[#2F313B] bg-[#13141A] p-1"
              aria-label="Pick an accent colour"
            />
            <input
              className="input max-w-[132px] font-mono text-[12px] uppercase"
              value={draft.accentColor}
              spellCheck={false}
              onChange={(event) => setDraft({ ...draft, accentColor: event.target.value })}
              aria-label="Accent hex colour"
            />
            <Button
              variant="secondary"
              onClick={() => setDraft({ ...draft, accentColor: DEFAULT_ACCENT })}
            >
              Reset
            </Button>
            <Button variant="primary" loading={saving} onClick={() => void save()}>
              <Save size={13} /> Save colour
            </Button>
          </div>

          <div className="mt-5 rounded-xl border border-[#24262F] bg-[#13141A] p-4">
            <p className="mb-3 text-[10px] font-medium uppercase tracking-[0.14em] text-dim">
              Preview
            </p>
            <div className="flex flex-wrap items-center gap-3">
              <span className="btn-primary pointer-events-none">
                <Gamepad2 size={14} /> Launch game
              </span>
              <span className="chip" style={{ color: "var(--accent)" }}>
                accent text
              </span>
              <span
                className="rounded-md border px-2 py-1 text-[11px]"
                style={{
                  borderColor: "rgb(var(--accent-rgb) / 0.35)",
                  background: "rgb(var(--accent-rgb) / 0.08)",
                  color: "var(--accent)",
                }}
              >
                selected row
              </span>
              <span
                className="h-2 w-24 overflow-hidden rounded-full bg-[#2A2C36]"
                aria-hidden
              >
                <span
                  className="block h-full w-2/3"
                  style={{ background: "var(--accent)" }}
                />
              </span>
            </div>
          </div>
        </Card>
        )}

        {tab === "curseforge" && (
        <Card className="p-4">
          <div className="mb-3 flex items-center justify-between">
            <div className="flex items-center gap-2">
              <KeyRound size={14} className="text-accent" />
              <h2 className="text-[13px] font-medium text-ink">CurseForge</h2>
              <Badge tone={draft.curseforgeApiKey ? "good" : "default"}>
                {draft.curseforgeApiKey ? "your key" : "shared key"}
              </Badge>
            </div>
            <Button
              variant="secondary"
              loading={checkingCf}
              onClick={async () => {
                setCheckingCf(true);
                try {
                  if (draft.curseforgeApiKey !== settings.curseforgeApiKey) {
                    await api.saveSettings(draft);
                    await refresh();
                  }
                  setCfCheck(await api.curseforgeCheck());
                } catch (error) {
                  setCfCheck(String(error));
                } finally {
                  setCheckingCf(false);
                }
              }}
            >
              Test
            </Button>
          </div>

          <p className="mb-3 text-[12px] leading-relaxed text-soft">
            Works out of the box with the shared public key that Prism, MultiMC and
            nrc all ship. Paste your own key to get your own quota — it then takes
            priority and the shared key is never used.
          </p>

          <Field label="Your API key (optional)">
            <input
              className="input font-mono text-[12px]"
              placeholder="paste from console.curseforge.com"
              value={draft.curseforgeApiKey ?? ""}
              onChange={(event) =>
                setDraft({
                  ...draft,
                  curseforgeApiKey: event.target.value || null,
                })
              }
            />
          </Field>

          {cfCheck && (
            <p
              className={
                cfCheck.toLowerCase().includes("works")
                  ? "mt-2 text-[11px] text-good"
                  : "mt-2 text-[11px] text-[#FF8F88]"
              }
            >
              {cfCheck}
            </p>
          )}
        </Card>
        )}

        {tab === "mcp" && (
        <Card className="p-4">
          <div className="mb-3 flex items-center justify-between">
            <div className="flex items-center gap-2">
              <ServerCog size={14} className="text-accent" />
              <h2 className="text-[13px] font-medium text-ink">MCP server</h2>
              {mcp && (
                <Badge tone={mcp.running ? "good" : "default"}>
                  {mcp.running ? "running" : "stopped"}
                </Badge>
              )}
            </div>
            <Toggle
              checked={draft.mcpEnabled}
              onChange={async (value) => {
                setDraft({ ...draft, mcpEnabled: value });
                try {
                  const status = await api.mcpToggle(value);
                  setMcp(status);
                  await refresh();
                } catch (error) {
                  toast(String(error), "error");
                }
              }}
            />
          </div>

          <p className="mb-3 text-[12px] leading-relaxed text-soft">
            Lets an AI assistant manage profiles, presets, mods, skins, accounts and
            servers. Loopback only, token required.
          </p>

          <div className="grid grid-cols-[110px_1fr] gap-3">
            <Field label="Port">
              <input
                className="input"
                type="number"
                min={1024}
                max={65000}
                value={draft.mcpPort}
                onChange={(event) =>
                  setDraft({ ...draft, mcpPort: Number(event.target.value) })
                }
              />
            </Field>
            <Field label="Endpoint">
              <input className="input font-mono text-[12px]" readOnly value={mcpUrl} />
            </Field>
          </div>

          <Field label="Token" className="mt-3">
            <div className="flex gap-2">
              <input
                className="input font-mono text-[12px]"
                readOnly
                value={draft.mcpToken}
              />
              <Button
                variant="secondary"
                title="Generate a new token and apply it immediately"
                onClick={async () => {
                  try {
                    const status = await api.mcpRotateToken();
                    setMcp(status);
                    setDraft({ ...draft, mcpToken: status.token });
                    await refresh();
                    toast("Token rotated", "success");
                  } catch (error) {
                    toast(String(error), "error");
                  }
                }}
              >
                <RefreshCw size={13} /> Rotate
              </Button>
            </div>
          </Field>

          <div className="mt-3 flex flex-wrap gap-2">
            <Button variant="secondary" onClick={() => void copy("config")}>
              {copied === "config" ? <Check size={13} /> : <Copy size={13} />}
              {copied === "config" ? "Copied" : "Copy config"}
            </Button>
            <Button variant="primary" onClick={() => void copy("instructions")}>
              {copied === "instructions" ? <Check size={13} /> : <Copy size={13} />}
              {copied === "instructions"
                ? "Copied"
                : "Copy AI instructions (with token)"}
            </Button>
          </div>

          <div className="mt-3 rounded-lg border border-[#22232C] bg-[#13141A] px-3 py-2.5">
            <div className="mb-1 flex items-center gap-1.5 text-[11px] text-dim">
              <Plug size={11} /> tools exposed
            </div>
            <p className="text-[11px] leading-relaxed text-muted">
              {mcp?.tools ? `${mcp.tools} tools` : "MCP tools"} · profiles · presets ·
              mods · skins &amp; accounts · servers · settings
            </p>
          </div>
        </Card>
        )}

        {tab === "data" && (
        <Card className="p-4">
          <h2 className="mb-2 text-[13px] font-medium text-ink">Data</h2>
          <p className="break-all rounded-md bg-[#13141A] px-2.5 py-2 font-mono text-[11px] text-soft">
            {dataDir || "…"}
          </p>
        </Card>
        )}

        <div className="flex items-center justify-between pb-2">
          <p className="text-[11px] text-dim">Weave Launcher</p>
          <Button variant="primary" loading={saving} onClick={() => void save()}>
            <Save size={14} /> Save settings
          </Button>
        </div>
      </div>
    </div>
  );
}
