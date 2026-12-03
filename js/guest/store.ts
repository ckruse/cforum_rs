const VISIT_KEY = "cf_guest_visit";
const READ_KEY = "cf_guest_read";
const WATCH_KEY = "cf_guest_watch";
const PREFS_KEY = "cf_guest_prefs";

export const VISIT_GAP = 30 * 60 * 1000;
export const READ_MAX_AGE = 120 * 24 * 60 * 60 * 1000;
export const READ_MAX_ENTRIES = 10_000;

export interface Visit {
  first: number;
  start: number;
  previous: number;
  last: number;
}

export interface Watched {
  url: string;
  subject: string;
  added: number;
}

export interface Prefs {
  markNew: boolean;
  closeRead: boolean;
  hideRead: boolean;
  foldQuotes: boolean;
  systemNotify: boolean;
}

export const DEFAULT_PREFS: Prefs = {
  markNew: true,
  closeRead: false,
  hideRead: false,
  foldQuotes: false,
  systemNotify: false,
};

export const storage = (): Storage | undefined => {
  try {
    const store = window.localStorage;
    const probe = "cf_storage_probe";
    store.setItem(probe, probe);
    store.removeItem(probe);
    return store;
  } catch {
    return undefined;
  }
};

const isRecord = (value: unknown): value is Record<string, unknown> =>
  typeof value === "object" && value !== null && !Array.isArray(value);

const readJson = (store: Storage, key: string): Record<string, unknown> => {
  try {
    const value: unknown = JSON.parse(store.getItem(key) ?? "null");
    return isRecord(value) ? value : {};
  } catch {
    return {};
  }
};

const writeJson = (store: Storage, key: string, value: unknown): void => {
  try {
    store.setItem(key, JSON.stringify(value));
  } catch {
    return;
  }
};

const num = (value: unknown): number | undefined =>
  typeof value === "number" && Number.isFinite(value) ? value : undefined;

export const touchVisit = (store: Storage, now = Date.now()): Visit => {
  const raw = readJson(store, VISIT_KEY);
  const last = num(raw.last);
  const first = num(raw.first) ?? now;
  let start = num(raw.start) ?? now;
  let previous = num(raw.previous) ?? now;

  if (last === undefined || now - last > VISIT_GAP) {
    previous = last === undefined ? now : start;
    start = now;
  }

  const visit = { first, start, previous, last: now };
  writeJson(store, VISIT_KEY, visit);
  return visit;
};

export const readMessages = (store: Storage): Map<string, number> => {
  const raw = readJson(store, READ_KEY);
  const read = new Map<string, number>();

  for (const [id, ts] of Object.entries(raw)) {
    const value = num(ts);
    if (value !== undefined) read.set(id, value);
  }

  return read;
};

export const recordRead = (store: Storage, ids: Iterable<string>, now = Date.now()): void => {
  const read = readMessages(store);
  for (const id of ids) read.set(id, now);

  const kept = [...read]
    .filter(([, ts]) => now - ts <= READ_MAX_AGE)
    .toSorted(([, a], [, b]) => b - a)
    .slice(0, READ_MAX_ENTRIES);

  writeJson(store, READ_KEY, Object.fromEntries(kept));
};

export const readPrefs = (store: Storage): Prefs => {
  const raw = readJson(store, PREFS_KEY);
  const flag = (key: keyof Prefs): boolean =>
    typeof raw[key] === "boolean" ? raw[key] : DEFAULT_PREFS[key];

  return {
    markNew: flag("markNew"),
    closeRead: flag("closeRead"),
    hideRead: flag("hideRead"),
    foldQuotes: flag("foldQuotes"),
    systemNotify: flag("systemNotify"),
  };
};

export const savePrefs = (store: Storage, prefs: Prefs): void => {
  writeJson(store, PREFS_KEY, prefs);
};

export const watchedThreads = (store: Storage): Map<string, Watched> => {
  const raw = readJson(store, WATCH_KEY);
  const watched = new Map<string, Watched>();

  for (const [id, entry] of Object.entries(raw)) {
    if (!isRecord(entry)) continue;

    const added = num(entry.added);
    const { url, subject } = entry;

    if (typeof url === "string" && typeof subject === "string" && added !== undefined) {
      watched.set(id, { url, subject, added });
    }
  }

  return watched;
};

export const setWatched = (store: Storage, threadId: string, entry: Watched | null): void => {
  const watched = watchedThreads(store);

  if (entry) watched.set(threadId, entry);
  else watched.delete(threadId);

  writeJson(store, WATCH_KEY, Object.fromEntries(watched));
};
