import {
  ICON,
  SUBSCRIBE_URL,
  UNSUBSCRIBE_URL,
  clickTarget,
  fallbackPayload,
  matchingClient,
  parsePayload,
} from "./push";

declare const self: ServiceWorkerGlobalScope;

const OBSOLETE_CACHE_PREFIX = "cf-offline-";

self.addEventListener("install", (event) => {
  event.waitUntil(self.skipWaiting());
});

self.addEventListener("activate", (event) => {
  event.waitUntil(
    caches
      .keys()
      .then((names) =>
        Promise.all(
          names
            .filter((name) => name.startsWith(OBSOLETE_CACHE_PREFIX))
            .map((name) => caches.delete(name)),
        ),
      )
      .then(() => self.clients.claim()),
  );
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
