export const SUBSCRIBE_URL = "/push/subscriptions";
export const UNSUBSCRIBE_URL = "/push/subscriptions/unsubscribe";
export const READ_URL = "/push/read";
export const READ_ACTION = "read";
export const ICON = "/assets/images/icon-192.png";
const FALLBACK_TITLE = "SELFHTML Forum";

export type Target = { notification: number } | { priv_message: number };

interface Payload {
  title: string;
  body: string;
  url: string;
  tag: string;
  renotify: boolean;
  target: Target | null;
  badge: number;
}

const text = (value: unknown, fallback = ""): string =>
  typeof value === "string" ? value : fallback;

const isId = (value: unknown): value is number =>
  typeof value === "number" && Number.isSafeInteger(value);

export const parseTarget = (value: unknown): Target | null => {
  if (typeof value !== "object" || value === null || Object.keys(value).length !== 1) return null;

  const record = value as Record<string, unknown>;

  if (isId(record.notification)) return { notification: record.notification };
  if (isId(record.priv_message)) return { priv_message: record.priv_message };

  return null;
};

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
    renotify: record.renotify === true,
    target: parseTarget(record.target),
    badge: typeof record.badge === "number" ? record.badge : 0,
  };
};

export const fallbackPayload = (origin: string): Payload => ({
  title: FALLBACK_TITLE,
  body: "Es gibt Neuigkeiten im Forum.",
  url: `${origin}/`,
  tag: "cf-fallback",
  renotify: false,
  target: null,
  badge: 0,
});

export const clickTarget = (data: unknown, origin: string): string => {
  const url =
    typeof data === "object" && data !== null ? (data as { url?: unknown }).url : undefined;

  if (typeof url === "string" && new URL(url, origin).origin === origin) return url;

  return `${origin}/`;
};

export const notificationTarget = (data: unknown): Target | null =>
  typeof data === "object" && data !== null
    ? parseTarget((data as { target?: unknown }).target)
    : null;

export const matchingClient = <T extends { url: string }>(
  clients: readonly T[],
  target: string,
): T | undefined => clients.find((client) => client.url === target);
