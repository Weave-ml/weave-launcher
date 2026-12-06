import clsx from "clsx";
import {
  Anchor,
  Axe,
  Castle,
  Cat,
  Compass,
  Crown,
  Diamond,
  Fish,
  Flame,
  Gem,
  Ghost,
  Hammer,
  Mountain,
  Pickaxe,
  Rocket,
  Shield,
  Skull,
  Sprout,
  Star,
  Swords,
  TreePine,
} from "lucide-react";
import type { LucideIcon } from "lucide-react";

/** nrc-style profile icons: a fixed set of glyphs on a loader-coloured tile. */
export const PROFILE_ICONS: { id: string; label: string; icon: LucideIcon }[] = [
  { id: "pickaxe", label: "Pickaxe", icon: Pickaxe },
  { id: "swords", label: "Swords", icon: Swords },
  { id: "shield", label: "Shield", icon: Shield },
  { id: "castle", label: "Castle", icon: Castle },
  { id: "crown", label: "Crown", icon: Crown },
  { id: "gem", label: "Gem", icon: Gem },
  { id: "diamond", label: "Diamond", icon: Diamond },
  { id: "flame", label: "Flame", icon: Flame },
  { id: "skull", label: "Skull", icon: Skull },
  { id: "ghost", label: "Ghost", icon: Ghost },
  { id: "rocket", label: "Rocket", icon: Rocket },
  { id: "compass", label: "Compass", icon: Compass },
  { id: "mountain", label: "Mountain", icon: Mountain },
  { id: "tree", label: "Tree", icon: TreePine },
  { id: "sprout", label: "Sprout", icon: Sprout },
  { id: "axe", label: "Axe", icon: Axe },
  { id: "hammer", label: "Hammer", icon: Hammer },
  { id: "anchor", label: "Anchor", icon: Anchor },
  { id: "fish", label: "Fish", icon: Fish },
  { id: "cat", label: "Cat", icon: Cat },
  { id: "star", label: "Star", icon: Star },
];

export function loaderTint(loader: string | null | undefined): {
  rgb: string;
  icon: LucideIcon;
} {
  if (loader === "weave") return { rgb: "99, 210, 190", icon: Pickaxe };
  if (loader === "neoforge") return { rgb: "232, 165, 92", icon: Flame };
  if (loader === "vanilla") return { rgb: "124, 203, 107", icon: Sprout };
  return { rgb: "219, 182, 155", icon: Pickaxe };
}

export function ProfileIcon({
  icon,
  loader,
  size = 48,
  className,
}: {
  icon: string | null | undefined;
  loader?: string | null;
  size?: number;
  className?: string;
}) {
  const tint = loaderTint(loader);
  const chosen = PROFILE_ICONS.find((entry) => entry.id === icon);
  const Glyph = chosen?.icon ?? tint.icon;
  return (
    <div
      className={clsx(
        "relative flex flex-none items-center justify-center overflow-hidden rounded-lg border",
        className,
      )}
      style={{
        width: size,
        height: size,
        borderColor: `rgba(${tint.rgb}, 0.35)`,
        backgroundColor: `rgba(${tint.rgb}, 0.10)`,
        backgroundImage: `radial-gradient(90% 90% at 30% 15%, rgba(${tint.rgb}, 0.28), transparent 70%)`,
      }}
    >
      <Glyph
        size={Math.round(size * 0.5)}
        strokeWidth={1.7}
        style={{ color: `rgb(${tint.rgb})` }}
      />
    </div>
  );
}

export function IconPicker({
  value,
  loader,
  onChange,
}: {
  value: string | null | undefined;
  loader?: string | null;
  onChange: (icon: string | null) => void;
}) {
  return (
    <div>
      <div className="grid grid-cols-7 gap-1.5">
        {PROFILE_ICONS.map((entry) => {
          const Glyph = entry.icon;
          const active = value === entry.id;
          return (
            <button
              key={entry.id}
              title={entry.label}
              onClick={() => onChange(entry.id)}
              className={clsx(
                "flex h-9 items-center justify-center rounded-md border transition-colors",
                active
                  ? "border-accent/70 bg-[#10222B] text-accent"
                  : "border-[#24262F] bg-[#13141A] text-muted hover:border-[#33363F] hover:text-ink",
              )}
            >
              <Glyph size={16} />
            </button>
          );
        })}
      </div>
      <button
        onClick={() => onChange(null)}
        className="mt-2 text-[11px] text-dim transition-colors hover:text-soft"
      >
        Reset to the loader icon
      </button>
    </div>
  );
}
