import { invoke } from "@tauri-apps/api/core";
import { fetchInstance } from "./auth.svelte";
import { reportError } from "./errors.svelte";
import { t } from "./i18n.svelte";

const POLL_INTERVAL_MS = 5000;
const MAX_CONSECUTIVE_ERRORS = 12;

export interface SlotWatch {
  location: string;
  worldName: string;
  userCount: number;
  capacity: number;
}

// Lives at module level so watches survive closing the world dialog.
let watches = $state<SlotWatch[]>([]);
const timers = new Map<string, ReturnType<typeof setTimeout>>();

export function getSlotWatches() {
  return {
    get list() {
      return watches;
    },
  };
}

export function isWatchingSlot(location: string): boolean {
  return watches.some((w) => w.location === location);
}

export function stopSlotWatch(location: string) {
  const timer = timers.get(location);
  if (timer !== undefined) clearTimeout(timer);
  timers.delete(location);
  watches = watches.filter((w) => w.location !== location);
}

function update(location: string, patch: Partial<SlotWatch>) {
  watches = watches.map((w) => (w.location === location ? { ...w, ...patch } : w));
}

async function poll(location: string, errors: number) {
  if (!isWatchingSlot(location)) return;
  let nextErrors = 0;
  try {
    const instance = await fetchInstance(location);
    if (!isWatchingSlot(location)) return;
    update(location, {
      userCount: instance.userCount,
      capacity: instance.capacity,
    });
    if (instance.userCount < instance.capacity) {
      stopSlotWatch(location);
      try {
        await invoke("invite_myself_to_instance", { location });
      } catch (e) {
        reportError(t("error.inviteFailed"), e);
      }
      return;
    }
  } catch {
    nextErrors = errors + 1;
    if (nextErrors >= MAX_CONSECUTIVE_ERRORS) {
      stopSlotWatch(location);
      return;
    }
  }
  if (!isWatchingSlot(location)) return;
  timers.set(
    location,
    setTimeout(() => void poll(location, nextErrors), POLL_INTERVAL_MS),
  );
}

export function startSlotWatch(info: SlotWatch) {
  if (isWatchingSlot(info.location)) return;
  watches = [...watches, info];
  void poll(info.location, 0);
}
