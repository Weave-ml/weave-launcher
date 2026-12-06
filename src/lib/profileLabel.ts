/** Formatting shared by Discord presence and page copy. */

export function loaderName(loader: string): string {
  if (loader === "neoforge") return "NeoForge";
  if (loader === "weave") return "Weave";
  if (loader === "fabric") return "Fabric";
  if (loader === "vanilla") return "Vanilla";
  return loader ? loader.charAt(0).toUpperCase() + loader.slice(1) : "Modded";
}

/** `Survival · Fabric 1.21.1`, the context line used on the Discord card. */
export function describeProfile(profile: {
  name: string;
  loader: string;
  minecraft: string;
}): string {
  return `${profile.name} · ${loaderName(profile.loader)} ${profile.minecraft}`;
}
