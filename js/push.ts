import { announce } from "./announce";
import { claimPush, currentUserId, pushOwnedByCurrentUser, releasePush } from "./push-owner";
import { getDocument, sendJson } from "./utils";

type PushState = "unsupported" | "apple-mobile" | "denied" | "inactive" | "active";

const STATUS: Record<PushState, string> = {
  unsupported: "Dieser Browser unterstützt keine Systembenachrichtigungen.",
  "apple-mobile":
    "Auf iPhone und iPad funktionieren Systembenachrichtigungen nur, wenn das Forum über „Teilen“ → „Zum Home-Bildschirm“ installiert und von dort geöffnet wurde.",
  denied:
    "Systembenachrichtigungen sind für das Forum in den Browser-Einstellungen blockiert. Erlauben Sie sie dort, um sie hier aktivieren zu können.",
  inactive: "Systembenachrichtigungen sind auf diesem Gerät nicht aktiv.",
  active: "Systembenachrichtigungen sind auf diesem Gerät aktiv.",
};

const BUTTON: Partial<Record<PushState, string>> = {
  inactive: "Auf diesem Gerät aktivieren",
  active: "Auf diesem Gerät deaktivieren",
};

const pushSupported = (): boolean =>
  "serviceWorker" in navigator && "PushManager" in window && "Notification" in window;

export const isAppleMobile = (userAgent: string, maxTouchPoints = 0): boolean =>
  /\b(iPhone|iPad|iPod)\b/.test(userAgent) ||
  (/\bMacintosh\b/.test(userAgent) && maxTouchPoints > 1);

export const decodeKey = (key: string): Uint8Array<ArrayBuffer> => {
  const base64 = key.replaceAll("-", "+").replaceAll("_", "/");
  const padded = base64.padEnd(Math.ceil(base64.length / 4) * 4, "=");
  return Uint8Array.from(atob(padded), (char) => char.charCodeAt(0));
};

const sameKey = (subscription: PushSubscription, key: Uint8Array): boolean => {
  const current = subscription.options.applicationServerKey;
  if (!current) return false;

  const bytes = new Uint8Array(current);
  return bytes.length === key.length && bytes.every((byte, index) => byte === key[index]);
};

const currentSubscription = async (): Promise<PushSubscription | null> => {
  if (!pushSupported()) return null;

  const registration = await navigator.serviceWorker.getRegistration();
  return (await registration?.pushManager.getSubscription()) ?? null;
};

const subscribeDevice = async (
  key: Uint8Array<ArrayBuffer>,
  url: string,
): Promise<string | null> => {
  const registration = await navigator.serviceWorker.ready;
  const existing = await registration.pushManager.getSubscription();

  if (existing && !sameKey(existing, key)) await existing.unsubscribe();

  const subscription = await registration.pushManager.subscribe({
    userVisibleOnly: true,
    applicationServerKey: key,
  });

  if (!(await sendJson(url, subscription.toJSON()))) return null;

  claimPush();
  return subscription.endpoint;
};

const unsubscribeDevice = async (url: string): Promise<string | null | undefined> => {
  const subscription = await currentSubscription();
  if (!subscription) return undefined;

  const { endpoint } = subscription;
  await subscription.unsubscribe();
  releasePush();

  return (await sendJson(url, { endpoint })) ? endpoint : null;
};

const markCurrentDevice = (section: HTMLElement, endpoint: string | undefined): void => {
  for (const item of section.querySelectorAll<HTMLElement>("[data-push-endpoint]")) {
    const current = endpoint !== undefined && item.dataset.pushEndpoint === endpoint;
    const label = item.querySelector(".device-label");
    const marker = label?.querySelector("[data-current-device]");

    if (current && label && !marker) {
      const hint = document.createElement("span");
      hint.dataset.currentDevice = "";
      hint.textContent = " (dieses Gerät)";
      label.append(hint);
    } else if (!current) {
      marker?.remove();
    }
  }
};

const detectState = async (known: ReadonlySet<string>): Promise<PushState> => {
  if (!pushSupported()) {
    return isAppleMobile(navigator.userAgent, navigator.maxTouchPoints)
      ? "apple-mobile"
      : "unsupported";
  }

  if (Notification.permission === "denied") return "denied";

  const subscription = await currentSubscription();

  return subscription && known.has(subscription.endpoint) ? "active" : "inactive";
};

const registeredEndpoints = (section: HTMLElement): Set<string> =>
  new Set(
    [...section.querySelectorAll<HTMLElement>("[data-push-endpoint][data-push-active]")].flatMap(
      (item) => (item.dataset.pushEndpoint ? [item.dataset.pushEndpoint] : []),
    ),
  );

const refreshDevices = async (section: HTMLElement): Promise<void> => {
  const selector = "[data-push-device-list]";
  const fresh = (await getDocument(location.href))?.querySelector(selector);

  if (fresh) section.querySelector(selector)?.replaceWith(document.adoptNode(fresh));
};

export const setupPushSettings = (section: HTMLElement): void => {
  const status = section.querySelector<HTMLElement>("[data-push-status]");
  const actions = section.querySelector<HTMLElement>("[data-push-actions]");
  const button = section.querySelector<HTMLButtonElement>("[data-push-toggle]");
  const { vapidKey, subscribeUrl, unsubscribeUrl } = section.dataset;

  if (!status || !actions || !button || !vapidKey || !subscribeUrl || !unsubscribeUrl) return;

  let state: PushState = "unsupported";
  const known = registeredEndpoints(section);

  const render = async (message?: string): Promise<void> => {
    state = await detectState(known);
    status.textContent = message ?? STATUS[state];

    const label = BUTTON[state];
    const hadFocus = document.activeElement === button;
    actions.hidden = label === undefined;
    if (label) button.textContent = label;

    if (hadFocus && actions.hidden) {
      status.tabIndex = -1;
      status.focus();
    }

    markCurrentDevice(section, (await currentSubscription())?.endpoint);
  };

  button.addEventListener("click", async () => {
    if (button.getAttribute("aria-disabled") === "true") return;

    button.setAttribute("aria-disabled", "true");
    button.dataset.busy = "";

    try {
      if (state === "active") {
        const endpoint = await unsubscribeDevice(unsubscribeUrl);
        if (endpoint) {
          known.delete(endpoint);
          await refreshDevices(section);
        }

        await render(endpoint === null ? "Das Gerät konnte nicht abgemeldet werden." : undefined);
      } else {
        const permission = await Notification.requestPermission();
        const endpoint =
          permission === "granted"
            ? await subscribeDevice(decodeKey(vapidKey), subscribeUrl)
            : null;

        if (endpoint) {
          known.add(endpoint);
          await refreshDevices(section);
        }

        await render(
          endpoint ? undefined : "Systembenachrichtigungen konnten nicht aktiviert werden.",
        );
      }
    } catch {
      await render("Systembenachrichtigungen konnten nicht aktiviert werden.");
    } finally {
      button.removeAttribute("aria-disabled");
      delete button.dataset.busy;
      announce(status.textContent ?? "");
    }
  });

  void render();
};

const LOGOUT_TIMEOUT = 1500;

export const setupLogoutEndpoint = (form: HTMLFormElement): void => {
  const field = form.elements.namedItem("push_endpoint");
  if (!(field instanceof HTMLInputElement) || !pushSupported()) return;

  let leaving = false;

  form.addEventListener("submit", (event) => {
    if (leaving) return;

    event.preventDefault();
    leaving = true;
    releasePush();

    const endpoint = currentSubscription().then((subscription) => {
      if (subscription) field.value = subscription.endpoint;
    });

    const timeout = new Promise((resolve) => setTimeout(resolve, LOGOUT_TIMEOUT));

    void Promise.race([endpoint, timeout])
      .catch(() => undefined)
      .finally(() => form.requestSubmit());
  });
};

const REACTIVATION_CHECKED = "cf_push_reactivation_checked";

const reactivationChecked = (userId: string): boolean => {
  try {
    return sessionStorage.getItem(REACTIVATION_CHECKED) === userId;
  } catch {
    return true;
  }
};

const markReactivationChecked = (userId: string): void => {
  try {
    sessionStorage.setItem(REACTIVATION_CHECKED, userId);
  } catch {
    return;
  }
};

export const reactivateDevice = async (form: HTMLFormElement): Promise<void> => {
  const url = form.dataset.pushReactivateUrl;
  const userId = currentUserId();

  if (!url || !userId || !pushSupported() || Notification.permission !== "granted") return;
  if (pushOwnedByCurrentUser() || reactivationChecked(userId)) return;

  const subscription = await currentSubscription();
  if (!subscription) return;

  if (await sendJson(url, { endpoint: subscription.endpoint })) claimPush();
  else markReactivationChecked(userId);
};
