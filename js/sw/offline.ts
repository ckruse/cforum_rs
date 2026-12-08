export const OFFLINE_URL = "/offline";
export const SKIP_WAITING = "skip-waiting";
const CACHE_PREFIX = "cf-offline-";

interface OfflineConfig {
  cacheName: string;
  urls: string[];
}

export const offlineConfig = (scriptUrl: string): OfflineConfig => {
  const params = new URL(scriptUrl).searchParams;
  const css = params.get("css");

  return {
    cacheName: `${CACHE_PREFIX}${params.get("v") ?? ""}:${css ?? ""}`,
    urls: css ? [OFFLINE_URL, css] : [OFFLINE_URL],
  };
};

export const staleCaches = (names: string[], current: string): string[] =>
  names.filter((name) => name.startsWith(CACHE_PREFIX) && name !== current);

export const isSkipWaiting = (data: unknown): boolean =>
  typeof data === "object" && data !== null && (data as { type?: unknown }).type === SKIP_WAITING;
