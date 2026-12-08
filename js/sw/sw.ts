import {
  ICON,
  SUBSCRIBE_URL,
  UNSUBSCRIBE_URL,
  clickTarget,
  fallbackPayload,
  matchingClient,
  parsePayload,
} from "./push";
import { OFFLINE_URL, isSkipWaiting, offlineConfig, staleCaches } from "./offline";

declare const self: ServiceWorkerGlobalScope;

const offline = offlineConfig(self.location.href);

const precache = async (): Promise<void> => {
  const cache = await caches.open(offline.cacheName);
  await cache.addAll(offline.urls);
};

self.addEventListener("install", (event) => {
  event.waitUntil(
    precache()
      .catch(() => undefined)
      .then(() => (self.registration.active ? undefined : self.skipWaiting())),
  );
});

const removeStaleCaches = async (): Promise<void> => {
  const names = await caches.keys();
  await Promise.all(staleCaches(names, offline.cacheName).map((name) => caches.delete(name)));
};

const enableNavigationPreload = async (): Promise<void> => {
  if ("navigationPreload" in self.registration) await self.registration.navigationPreload.enable();
};

self.addEventListener("activate", (event) => {
  event.waitUntil(
    Promise.all([
      self.clients.claim(),
      removeStaleCaches(),
      enableNavigationPreload().catch(() => undefined),
    ]),
  );
});

self.addEventListener("message", (event) => {
  if (isSkipWaiting(event.data)) event.waitUntil(self.skipWaiting());
});

const offlinePage = async (): Promise<Response> =>
  (await caches.match(OFFLINE_URL, { cacheName: offline.cacheName })) ?? Response.error();

const navigate = async (event: FetchEvent): Promise<Response> => {
  try {
    const preloaded = (await event.preloadResponse) as Response | undefined;
    return preloaded ?? (await fetch(event.request));
  } catch {
    return offlinePage();
  }
};

self.addEventListener("fetch", (event) => {
  if (event.request.mode !== "navigate" || event.request.method !== "GET") return;

  event.respondWith(navigate(event));
});

const readJson = (event: PushEvent): unknown => {
  try {
    return event.data?.json();
  } catch {
    return null;
  }
};

const setBadge = async (count: number): Promise<void> => {
  if (!("setAppBadge" in self.navigator)) return;

  await (count > 0 ? self.navigator.setAppBadge(count) : self.navigator.clearAppBadge());
};

self.addEventListener("push", (event) => {
  const payload =
    parsePayload(readJson(event), self.location.origin) ?? fallbackPayload(self.location.origin);

  event.waitUntil(
    Promise.all([
      self.registration.showNotification(payload.title, {
        body: payload.body,
        tag: payload.tag,
        icon: ICON,
        data: { url: payload.url },
      }),
      setBadge(payload.badge).catch(() => undefined),
    ]),
  );
});

self.addEventListener("notificationclick", (event) => {
  event.notification.close();

  const target = clickTarget(event.notification.data, self.location.origin);

  event.waitUntil(
    self.clients.matchAll({ type: "window", includeUncontrolled: true }).then((windows) => {
      const existing = matchingClient(windows, target);
      return existing ? existing.focus() : self.clients.openWindow(target);
    }),
  );
});

const post = (url: string, body: unknown): Promise<Response> =>
  fetch(url, {
    method: "POST",
    credentials: "same-origin",
    headers: { "content-type": "application/json" },
    body: JSON.stringify(body),
  });

self.addEventListener("pushsubscriptionchange", (event) => {
  const { oldSubscription, newSubscription } = event as PushSubscriptionChangeEvent;

  const resubscribe = async (): Promise<void> => {
    const key = oldSubscription?.options.applicationServerKey;
    const subscription =
      newSubscription ??
      (key
        ? await self.registration.pushManager.subscribe({
            userVisibleOnly: true,
            applicationServerKey: key,
          })
        : null);

    if (subscription) await post(SUBSCRIBE_URL, subscription.toJSON());
    if (oldSubscription && oldSubscription.endpoint !== subscription?.endpoint) {
      await post(UNSUBSCRIBE_URL, { endpoint: oldSubscription.endpoint });
    }
  };

  event.waitUntil(resubscribe().catch(() => undefined));
});
