export const OFFLINE_URL = "/offline";
export const CACHE_PREFIX = "cf-offline-";
export const CACHE_NAME = `${CACHE_PREFIX}v2`;

const REFERENCE = /\b(href|src|srcset)="([^"]+)"/g;

const candidates = (attribute: string, value: string): string[] =>
  attribute === "srcset"
    ? value.split(",").map((candidate) => candidate.trim().split(/\s+/)[0] ?? "")
    : [value];

export const offlineAssets = (html: string, base: string): string[] => {
  const origin = new URL(base).origin;
  const assets = new Set<string>();

  for (const [, attribute = "", value = ""] of html.matchAll(REFERENCE)) {
    for (const raw of candidates(attribute, value.replaceAll("&amp;", "&"))) {
      if (!raw) continue;

      const url = new URL(raw, base);

      if (url.origin === origin && url.pathname.startsWith("/assets/")) {
        assets.add(url.href);
      }
    }
  }

  return [...assets];
};

export const staleCaches = (names: string[]): string[] =>
  names.filter((name) => name.startsWith(CACHE_PREFIX) && name !== CACHE_NAME);

export const precacheOffline = async (cache: Cache, base: string): Promise<void> => {
  const response = await fetch(new URL(OFFLINE_URL, base), { cache: "no-store" });

  if (!response.ok) return;

  const html = await response.clone().text();

  await cache.put(OFFLINE_URL, response);
  await Promise.allSettled(offlineAssets(html, base).map((url) => cache.add(url)));
};

export const isAssetRequest = (
  request: { method: string; url: string },
  origin: string,
): boolean => {
  if (request.method !== "GET") return false;

  const url = new URL(request.url);
  return url.origin === origin && url.pathname.startsWith("/assets/");
};
