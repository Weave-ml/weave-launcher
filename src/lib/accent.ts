export const DEFAULT_ACCENT = "#1FC7FF";

const HEX = /^#?([0-9a-f]{6})$/i;

function channels(value: string): [number, number, number] | null {
  const match = HEX.exec(value.trim());
  if (!match) return null;
  const numeric = parseInt(match[1], 16);
  return [(numeric >> 16) & 255, (numeric >> 8) & 255, numeric & 255];
}

function hexOf([r, g, b]: [number, number, number]): string {
  return `#${[r, g, b]
    .map((part) => Math.max(0, Math.min(255, Math.round(part))).toString(16).padStart(2, "0"))
    .join("")}`.toUpperCase();
}

function mix(
  rgb: [number, number, number],
  target: [number, number, number],
  amount: number,
): [number, number, number] {
  return [
    rgb[0] + (target[0] - rgb[0]) * amount,
    rgb[1] + (target[1] - rgb[1]) * amount,
    rgb[2] + (target[2] - rgb[2]) * amount,
  ];
}

/** `#1fc7ff`, `1FC7FF` and `#1FC7FF` all normalise to the same value. */
export function normalizeAccent(value: string | null | undefined): string | null {
  if (!value) return null;
  const rgb = channels(value);
  return rgb ? hexOf(rgb) : null;
}

/**
 * Writes the accent and its derived shades to the document. Everything in the
 * UI reads these variables, so one assignment restyles buttons, highlights and
 * inline gradients at once.
 */
export function applyAccent(value: string | null | undefined): void {
  const hex = normalizeAccent(value) ?? DEFAULT_ACCENT;
  const rgb = channels(hex);
  if (!rgb) return;
  const darker = mix(rgb, [0, 0, 0], 0.18);
  const lighter = mix(rgb, [255, 255, 255], 0.24);
  // Bright accents need dark labels; dark accents need white ones.
  const luminance = (0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2]) / 255;
  const root = document.documentElement;
  root.style.setProperty("--accent", hex);
  root.style.setProperty("--accent-rgb", rgb.join(" "));
  root.style.setProperty("--accent-dim", hexOf(darker));
  root.style.setProperty("--accent-dim-rgb", darker.map(Math.round).join(" "));
  root.style.setProperty("--accent-hover", hexOf(lighter));
  root.style.setProperty("--accent-ink", luminance > 0.55 ? "#07151C" : "#FFFFFF");
}

export const ACCENT_PRESETS = [
  { name: "Ice", value: "#1FC7FF" },
  { name: "Lunar", value: "#7A5CFA" },
  { name: "Bolt", value: "#FFD34D" },
  { name: "Ember", value: "#FF7A45" },
  { name: "Rose", value: "#FF5C8A" },
  { name: "Mint", value: "#3DE8B0" },
  { name: "Lime", value: "#A3E635" },
  { name: "Frost", value: "#E8EDF7" },
] as const;
