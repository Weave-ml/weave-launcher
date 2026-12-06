import { getCurrentWindow } from "@tauri-apps/api/window";
import clsx from "clsx";
import {
  BarChart3,
  Cloud,
  LayoutGrid,
  Layers,
  Minus,
  Play,
  Puzzle,
  Server,
  Settings,
  Shirt,
  Square,
  SquareTerminal,
  X,
} from "lucide-react";
import type { ReactNode } from "react";
import type { Page } from "../App";
import { PlayerHead } from "./PlayerRig";
import { useActiveSkin } from "../hooks/useSkin";
import { activeAccount as pickAccount, useLauncher } from "../store";
import icon from "../assets/icon.png";

/** nrc's rail order: Play, Profiles, Mods, Skins, then our additions. */
const NAV: { id: Page; label: string; icon: typeof Play }[] = [
  { id: "play", label: "Play", icon: Play },
  { id: "profiles", label: "Profiles", icon: LayoutGrid },
  { id: "mods", label: "Mods", icon: Puzzle },
  { id: "skins", label: "Skins", icon: Shirt },
  { id: "presets", label: "Presets", icon: Layers },
  { id: "servers", label: "Servers", icon: Server },
  { id: "stats", label: "Stats", icon: BarChart3 },
  { id: "hosting", label: "Hosting", icon: Cloud },
];

const win = getCurrentWindow();

/** The launcher chrome: nrc's vertical navbar plus its top bar, Lunar's colours. */
export function AppShell({
  page,
  onNavigate,
  onOpenAccount,
  onOpenInstances,
  children,
}: {
  page: Page;
  onNavigate: (page: Page) => void;
  onOpenAccount: () => void;
  onOpenInstances: () => void;
  children: ReactNode;
}) {
  const account = useLauncher(pickAccount);
  const skin = useActiveSkin();

  return (
    <div className="relative flex h-screen w-full overflow-hidden bg-window">
      <div
        className="pointer-events-none absolute inset-x-0 top-0 z-50 h-px"
        style={{
          background:
            "linear-gradient(to right, transparent, rgb(var(--accent-rgb) / 0.45), transparent)",
        }}
      />
      <aside className="flex w-[96px] flex-none flex-col items-center border-r border-[#1B1D26] bg-[#0B0C11]/95 py-6">
        <button
          onClick={() => onNavigate("play")}
          title="Weave Launcher"
          className="group relative h-12 w-12 overflow-hidden rounded-xl border border-[#262832] transition-colors hover:border-[#3A3D4A]"
        >
          <img
            src={icon}
            alt="Weave Launcher"
            className="h-full w-full object-cover"
            draggable={false}
          />
        </button>

        <nav className="mt-8 flex flex-1 flex-col items-center gap-1.5">
          {NAV.map(({ id, label, icon: Icon }) => {
            const active = page === id || (page === "profile" && id === "profiles");
            return (
              <button
                key={id}
                onClick={() => onNavigate(id)}
                title={label}
                className={clsx(
                  "relative flex h-[54px] w-[74px] flex-col items-center justify-center gap-1 rounded-lg transition-colors",
                  active
                    ? "bg-[#191B22] text-ink"
                    : "text-[#666875] hover:bg-[#14151B] hover:text-soft",
                )}
              >
                {active && (
                  <>
                    <span className="absolute left-0 top-1/2 h-7 w-[2px] -translate-y-1/2 rounded-full bg-accent" />
                    <span
                      className="absolute inset-0 -z-10 rounded-lg"
                      style={{
                        background:
                          "radial-gradient(60% 80% at 50% 50%, rgb(var(--accent-rgb) / 0.10), transparent)",
                      }}
                    />
                  </>
                )}
                <Icon size={22} strokeWidth={1.8} />
                <span className="text-[9.5px] font-medium tracking-wide">{label}</span>
              </button>
            );
          })}
        </nav>

        <button
          onClick={() => onNavigate("settings")}
          title="Settings"
          className={clsx(
            "relative mt-2 flex h-[54px] w-[74px] flex-col items-center justify-center gap-1 rounded-lg transition-colors",
            page === "settings"
              ? "bg-[#191B22] text-ink"
              : "text-[#666875] hover:bg-[#14151B] hover:text-soft",
          )}
        >
          {page === "settings" && (
            <span className="absolute left-0 top-1/2 h-7 w-[2px] -translate-y-1/2 rounded-full bg-accent" />
          )}
          <Settings size={22} strokeWidth={1.8} />
          <span className="text-[9.5px] font-medium tracking-wide">Settings</span>
        </button>
      </aside>

      <div className="flex min-w-0 flex-1 flex-col">
        <header
          data-tauri-drag-region
          className="flex h-20 flex-none items-center justify-between border-b border-[#1B1D26] px-7"
        >
          <div className="flex flex-col" data-tauri-drag-region>
            <h1 className="font-smallcaps text-[19px] font-bold tracking-[0.06em] text-ink">
              Weave Launcher
            </h1>
            <p className="text-[10.5px] uppercase tracking-[0.16em] text-dim">
              skip the setup. play.
            </p>
          </div>

          <div className="flex items-center gap-4">
            <button
              onClick={onOpenInstances}
              title="Instances — running and crashed games"
              className="flex items-center gap-2 rounded-lg border border-[#24262F] bg-[#13141A] px-2.5 py-2 text-[11.5px] text-soft transition-colors hover:border-[#33363F] hover:bg-[#191B22] hover:text-ink"
            >
              <SquareTerminal size={15} />
              <span>Instances</span>
            </button>

            <button
              onClick={onOpenAccount}
              className="flex items-center gap-2.5 rounded-lg border border-[#24262F] bg-[#13141A] py-1.5 pl-1.5 pr-3 transition-colors hover:border-[#33363F] hover:bg-[#191B22]"
            >
              <PlayerHead skin={skin} size={28} />
              <span className="flex flex-col items-start leading-tight">
                <span className="text-[12px] font-medium text-ink">
                  {account ? account.name : "No account"}
                </span>
                <span className="text-[10px] text-dim">
                  {account ? (account.kind === "msa" ? "Microsoft" : "Offline") : "Not signed in"}
                </span>
              </span>
              {account?.expired && <span className="h-1.5 w-1.5 rounded-full bg-gold" />}
            </button>

            <div className="ml-1 flex items-center gap-1">
              <WindowButton onClick={() => void win.minimize()} label="Minimize">
                <Minus size={14} />
              </WindowButton>
              <WindowButton onClick={() => void win.toggleMaximize()} label="Maximize">
                <Square size={11} />
              </WindowButton>
              <WindowButton onClick={() => void win.close()} label="Close" danger>
                <X size={15} />
              </WindowButton>
            </div>
          </div>
        </header>

        <main className="relative min-h-0 flex-1 overflow-hidden">{children}</main>
      </div>
    </div>
  );
}

function WindowButton({
  onClick,
  label,
  children,
  danger,
}: {
  onClick: () => void;
  label: string;
  children: ReactNode;
  danger?: boolean;
}) {
  return (
    <button
      onClick={onClick}
      title={label}
      className={clsx(
        "rounded-md p-2 text-muted transition-colors",
        danger ? "hover:bg-[#3A1B1D] hover:text-[#FF8F88]" : "hover:bg-[#191B22] hover:text-ink",
      )}
    >
      {children}
    </button>
  );
}
