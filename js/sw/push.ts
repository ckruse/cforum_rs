export const SUBSCRIBE_URL = "/push/subscriptions";
export const UNSUBSCRIBE_URL = "/push/subscriptions/unsubscribe";
export const ICON = "/assets/images/icon-192.png";
export const FALLBACK_TITLE = "SELFHTML Forum";

export interface Payload {
  title: string;
  body: string;
  url: string;
  tag: string;
  badge: number;
}

const text = (value: unknown, fallback = ""): string =>
  typeof value === "string" ? value : fallback;

export const parsePayload = (data: unknown, origin: string): Payload | null => {
  if (typeof data !== "object" || data === null) return null;

  const record = data as Record<string, unknown>;
  const url = text(record.url);

  if (!url || new URL(url, origin).origin !== origin) return null;

  return {
    title: text(record.title, FALLBACK_TITLE),
    body: text(record.body),
    url,
    tag: text(record.tag, url),
    badge: typeof record.badge === "number" ? record.badge : 0,
  };
};

export const fallbackPayload = (origin: string): Payload => ({
  title: FALLBACK_TITLE,
  body: "Es gibt Neuigkeiten im Forum.",
  url: `${origin}/`,
  tag: "cf-fallback",
  badge: 0,
});

export const clickTarget = (data: unknown, origin: string): string => {
  const url =
    typeof data === "object" && data !== null ? (data as { url?: unknown }).url : undefined;

  if (typeof url === "string" && new URL(url, origin).origin === origin) return url;

  return `${origin}/`;
};

export const matchingClient = <T extends { url: string }>(
  clients: readonly T[],
  target: string,
): T | undefined => clients.find((client) => client.url === target);
