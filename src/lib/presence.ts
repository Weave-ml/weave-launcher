import { useEffect, useId } from "react";
import { api } from "../api";

/**
 * Reports what the launcher is doing to Discord Rich Presence.
 *
 * The current page is the *base* activity; dialogs push an entry on top so the
 * card follows the user ("Looking at a mod" while a version list is open) and
 * falls back to the page when they close. A running game is handled by the
 * Rust backend and always wins over this.
 */

interface PresenceActivity {
  details: string;
  context: string;
}

let base: PresenceActivity = { details: "In the launcher", context: "Ready to play" };
const overrides: Array<{ key: string; activity: PresenceActivity }> = [];

let applied = "";
let lastSent = 0;
let timer: number | undefined;

/** Discord rate-limits activity updates; 1 per second is plenty for a UI. */
const MIN_INTERVAL_MS = 900;

function effective(): PresenceActivity {
  return overrides.length > 0 ? overrides[overrides.length - 1].activity : base;
}

function flush() {
  timer = undefined;
  const activity = effective();
  const signature = `${activity.details}\u0000${activity.context}`;
  if (signature === applied) return;
  applied = signature;
  lastSent = Date.now();
  // Plain `bun run dev` has no Tauri shell; presence just stays quiet there.
  void api.setPresence(activity.details, activity.context).catch(() => undefined);
}

function schedule() {
  if (timer !== undefined) return;
  const wait = Math.max(0, MIN_INTERVAL_MS - (Date.now() - lastSent));
  if (wait === 0) flush();
  else timer = window.setTimeout(flush, wait);
}

export function setBasePresence(details: string, context = "") {
  base = { details, context };
  schedule();
}

export function pushPresence(key: string, details: string, context = "") {
  const activity = { details, context };
  const existing = overrides.find((entry) => entry.key === key);
  // Update in place: re-rendering a dialog must not move it above a newer one.
  if (existing) existing.activity = activity;
  else overrides.push({ key, activity });
  schedule();
}

export function popPresence(key: string) {
  const index = overrides.findIndex((entry) => entry.key === key);
  if (index === -1) return;
  overrides.splice(index, 1);
  schedule();
}

/**
 * Keeps an activity on top while the calling component says `when`. Updates
 * happen in place, and the entry is removed when the component unmounts, so
 * nested dialogs unwind in the right order.
 */
export function usePresence(details: string, context = "", when = true) {
  const key = useId();
  useEffect(() => {
    if (!when) {
      popPresence(key);
      return;
    }
    pushPresence(key, details, context);
  }, [key, details, context, when]);
  useEffect(() => () => popPresence(key), [key]);
}
