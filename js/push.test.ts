// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from "vitest";

import {
  decodeKey,
  isAppleMobile,
  reactivateDevice,
  setupLogoutEndpoint,
  setupPushSettings,
} from "./push";

const section = (devices = ""): HTMLElement => {
  document.body.innerHTML = `
    <section data-push-settings data-vapid-key="AQID" data-subscribe-url="/push/subscriptions" data-unsubscribe-url="/push/subscriptions/unsubscribe">
      <p data-push-status>Systembenachrichtigungen benötigen JavaScript.</p>
      <p data-push-actions hidden><button type="button" data-push-toggle>Auf diesem Gerät aktivieren</button></p>
      <div data-push-device-list><ul>${devices}</ul></div>
    </section>`;

  return document.querySelector<HTMLElement>("[data-push-settings]") as HTMLElement;
};

const flush = () => new Promise((resolve) => setTimeout(resolve, 0));

const fakeSubscription = (endpoint: string, onUnsubscribe: () => void) => ({
  endpoint,
  options: { applicationServerKey: decodeKey("AQID").buffer },
  toJSON: () => ({ endpoint, keys: { p256dh: "p", auth: "a" } }),
  unsubscribe: vi.fn(async () => {
    onUnsubscribe();
    return true;
  }),
});

const stubPush = (
  endpoint: string | null,
  permission: NotificationPermission = "default",
  newEndpoint = "https://push.example.org/new",
) => {
  let subscription: ReturnType<typeof fakeSubscription> | null = null;
  const clear = () => {
    subscription = null;
  };

  if (endpoint) subscription = fakeSubscription(endpoint, clear);

  const registration = {
    pushManager: {
      getSubscription: vi.fn(async () => subscription),
      subscribe: vi.fn(async () => {
        subscription = fakeSubscription(newEndpoint, clear);
        return subscription;
      }),
    },
  };

  vi.stubGlobal("PushManager", {});
  vi.stubGlobal("Notification", {
    permission,
    requestPermission: vi.fn(async () => "granted"),
  });
  vi.stubGlobal(
    "fetch",
    vi.fn(async () => new Response(null, { status: 204 })),
  );
  Object.defineProperty(navigator, "serviceWorker", {
    configurable: true,
    value: {
      getRegistration: vi.fn(async () => registration),
      ready: Promise.resolve(registration),
    },
  });
};

const stubDeviceList = (html: string): void => {
  vi.mocked(fetch).mockImplementation(async (_url, init) =>
    init?.method === "POST"
      ? new Response(null, { status: 204 })
      : new Response(`<div data-push-device-list>${html}</div>`),
  );
};

const logoutForm = (): HTMLFormElement => {
  document.body.dataset.userId = "1";
  document.body.innerHTML = `
    <form action="/logout" method="post" data-push-reactivate-url="/push/subscriptions/reactivate">
      <input type="hidden" name="push_endpoint" value="">
      <button type="submit">abmelden</button>
    </form>`;

  return document.querySelector("form") as HTMLFormElement;
};

afterEach(() => {
  localStorage.clear();
  sessionStorage.clear();
  delete document.body.dataset.userId;
  vi.unstubAllGlobals();
  Reflect.deleteProperty(navigator, "serviceWorker");
});

describe("decodeKey", () => {
  it("decodes base64url without padding", () => {
    expect([...decodeKey("AQID")]).toEqual([1, 2, 3]);
    expect([...decodeKey("-_8")]).toEqual([251, 255]);
  });
});

describe("isAppleMobile", () => {
  it("detects iPhone and iPad", () => {
    expect(isAppleMobile("Mozilla/5.0 (iPhone; CPU iPhone OS 26_1 like Mac OS X)")).toBe(true);
    expect(isAppleMobile("Mozilla/5.0 (iPad; CPU OS 18_0 like Mac OS X)")).toBe(true);
    expect(isAppleMobile("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7)")).toBe(false);
  });

  it("detects iPads posing as Macs by their touch points", () => {
    const ua = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7)";

    expect(isAppleMobile(ua, 5)).toBe(true);
    expect(isAppleMobile(ua, 0)).toBe(false);
  });
});

describe("setupPushSettings", () => {
  it("explains missing support and keeps the button hidden", async () => {
    const element = section();

    setupPushSettings(element);
    await flush();

    expect(element.querySelector("[data-push-status]")?.textContent).toBe(
      "Dieser Browser unterstützt keine Systembenachrichtigungen.",
    );
    expect(element.querySelector<HTMLElement>("[data-push-actions]")?.hidden).toBe(true);
  });

  it("marks the registered device and offers deactivation", async () => {
    stubPush("https://push.example.org/a", "granted");
    const element = section(`
      <li data-push-endpoint="https://push.example.org/a" data-push-active><span class="device-label">Firefox auf Android</span></li>
      <li data-push-endpoint="https://push.example.org/b" data-push-active><span class="device-label">Chrome auf Windows</span></li>`);

    setupPushSettings(element);
    await flush();

    const labels = [...element.querySelectorAll(".device-label")].map((label) => label.textContent);

    expect(labels).toEqual(["Firefox auf Android (dieses Gerät)", "Chrome auf Windows"]);
    expect(element.querySelector("[data-push-toggle]")?.textContent).toBe(
      "Auf diesem Gerät deaktivieren",
    );
  });

  it("reports the device as active right after activating it", async () => {
    stubPush(null);
    stubDeviceList(
      `<ul><li data-push-endpoint="https://push.example.org/new" data-push-active><span class="device-label">Firefox auf Android</span></li></ul>`,
    );
    const element = section();

    setupPushSettings(element);
    await flush();

    element.querySelector<HTMLButtonElement>("[data-push-toggle]")?.click();
    await flush();
    await flush();

    expect(fetch).toHaveBeenCalledWith("/push/subscriptions", expect.anything());
    expect(element.querySelector("[data-push-status]")?.textContent).toBe(
      "Systembenachrichtigungen sind auf diesem Gerät aktiv.",
    );
    expect(element.querySelector("[data-push-toggle]")?.textContent).toBe(
      "Auf diesem Gerät deaktivieren",
    );
    expect(element.querySelector(".device-label")?.textContent).toBe(
      "Firefox auf Android (dieses Gerät)",
    );
  });

  it("reports the device as inactive right after deactivating it", async () => {
    stubPush("https://push.example.org/a", "granted");
    stubDeviceList("<p>Es sind keine Geräte registriert.</p>");
    const element = section(`
      <li data-push-endpoint="https://push.example.org/a" data-push-active><span class="device-label">Firefox auf Android</span></li>`);

    setupPushSettings(element);
    await flush();

    element.querySelector<HTMLButtonElement>("[data-push-toggle]")?.click();
    await flush();
    await flush();

    expect(fetch).toHaveBeenCalledWith("/push/subscriptions/unsubscribe", expect.anything());
    expect(element.querySelector("[data-push-status]")?.textContent).toBe(
      "Systembenachrichtigungen sind auf diesem Gerät nicht aktiv.",
    );
    expect(element.querySelector("[data-push-toggle]")?.textContent).toBe(
      "Auf diesem Gerät aktivieren",
    );
    expect(element.querySelector("[data-push-endpoint]")).toBeNull();
    expect(element.querySelector("[data-push-device-list]")?.textContent).toBe(
      "Es sind keine Geräte registriert.",
    );
  });

  it("keeps the button focusable while busy and ignores repeated clicks", async () => {
    stubPush(null);
    const element = section();

    setupPushSettings(element);
    await flush();

    const button = element.querySelector<HTMLButtonElement>(
      "[data-push-toggle]",
    ) as HTMLButtonElement;
    button.click();

    expect(button.disabled).toBe(false);
    expect(button.getAttribute("aria-disabled")).toBe("true");

    button.click();
    await flush();
    await flush();

    expect(Notification.requestPermission).toHaveBeenCalledTimes(1);
    expect(button.hasAttribute("aria-disabled")).toBe(false);
  });

  it("moves focus to the status when the button disappears", async () => {
    stubPush(null);
    const notification = {
      permission: "default" as NotificationPermission,
      requestPermission: vi.fn(async () => {
        notification.permission = "denied";
        return "denied";
      }),
    };
    vi.stubGlobal("Notification", notification);
    const element = section();

    setupPushSettings(element);
    await flush();

    const button = element.querySelector<HTMLButtonElement>(
      "[data-push-toggle]",
    ) as HTMLButtonElement;
    button.focus();
    button.click();
    await flush();
    await flush();

    expect(element.querySelector<HTMLElement>("[data-push-actions]")?.hidden).toBe(true);
    expect(document.activeElement).toBe(element.querySelector("[data-push-status]"));
  });

  it("explains blocked permissions", async () => {
    stubPush(null, "denied");
    const element = section();

    setupPushSettings(element);
    await flush();

    expect(element.querySelector("[data-push-status]")?.textContent).toContain("blockiert");
    expect(element.querySelector<HTMLElement>("[data-push-actions]")?.hidden).toBe(true);
  });
});

describe("setupLogoutEndpoint", () => {
  it("submits the endpoint with the logout form without unsubscribing the browser", async () => {
    stubPush("https://push.example.org/a", "granted");
    const form = logoutForm();
    localStorage.setItem("cf_push_user", "1");
    const submit = vi.spyOn(form, "requestSubmit").mockImplementation(() => undefined);
    const subscription = await (
      await navigator.serviceWorker.getRegistration()
    )?.pushManager.getSubscription();

    setupLogoutEndpoint(form);
    form.dispatchEvent(new Event("submit", { cancelable: true }));
    await flush();
    await flush();

    expect(form.querySelector<HTMLInputElement>("[name=push_endpoint]")?.value).toBe(
      "https://push.example.org/a",
    );
    expect(subscription?.unsubscribe).not.toHaveBeenCalled();
    expect(localStorage.getItem("cf_push_user")).toBeNull();
    expect(submit).toHaveBeenCalled();
  });
});

describe("reactivateDevice", () => {
  it("reactivates the device and claims it for the current user", async () => {
    stubPush("https://push.example.org/a", "granted");
    const form = logoutForm();

    await reactivateDevice(form);

    expect(fetch).toHaveBeenCalledWith("/push/subscriptions/reactivate", expect.anything());
    expect(localStorage.getItem("cf_push_user")).toBe("1");
  });
});
