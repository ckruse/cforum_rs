// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from "vitest";

import { notifySystem, showSystemNotification } from "./system-notification";

const stub = ({
  hidden,
  focused,
  subscribed,
}: {
  hidden: boolean;
  focused: boolean;
  subscribed: boolean;
}) => {
  const showNotification = vi.fn(async () => undefined);
  const registration = {
    showNotification,
    pushManager: { getSubscription: vi.fn(async () => (subscribed ? { endpoint: "x" } : null)) },
  };

  vi.stubGlobal("Notification", { permission: "granted" });
  document.body.dataset.userId = "1";
  localStorage.setItem("cf_push_user", "1");
  vi.spyOn(document, "hidden", "get").mockReturnValue(hidden);
  vi.spyOn(document, "hasFocus").mockReturnValue(focused);
  Object.defineProperty(navigator, "serviceWorker", {
    configurable: true,
    value: { getRegistration: vi.fn(async () => registration) },
  });

  return showNotification;
};

afterEach(() => {
  localStorage.clear();
  delete document.body.dataset.userId;
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
  Reflect.deleteProperty(navigator, "serviceWorker");
});

describe("notifySystem", () => {
  it("shows a system notification while the tab is hidden", async () => {
    const show = stub({ hidden: true, focused: false, subscribed: true });

    await notifySystem("Neue Antwort", "https://forum.example.org/notifications/1");

    expect(show).toHaveBeenCalledWith("SELFHTML Forum", {
      body: "Neue Antwort",
      tag: "https://forum.example.org/notifications/1",
      icon: "/assets/images/icon-192.png",
      data: { url: "https://forum.example.org/notifications/1" },
    });
  });

  it("stays quiet when this device is not subscribed", async () => {
    const show = stub({ hidden: true, focused: false, subscribed: false });

    await notifySystem("Neue Antwort", "/notifications/1");

    expect(show).not.toHaveBeenCalled();
  });

  it("stays quiet when the subscription belongs to another user", async () => {
    const show = stub({ hidden: true, focused: false, subscribed: true });
    localStorage.setItem("cf_push_user", "2");

    await notifySystem("Neue Antwort", "/notifications/1");

    expect(show).not.toHaveBeenCalled();
  });
});

describe("showSystemNotification", () => {
  it("shows a notification without a push subscription", async () => {
    const show = stub({ hidden: true, focused: false, subscribed: false });

    await showSystemNotification("Neue Antwort", "/t1#m7", "/t1");

    expect(show).toHaveBeenCalledWith("SELFHTML Forum", {
      body: "Neue Antwort",
      tag: "/t1",
      icon: "/assets/images/icon-192.png",
      data: { url: "/t1#m7" },
    });
  });

  it("stays quiet while the user is looking at the page", async () => {
    const show = stub({ hidden: false, focused: true, subscribed: false });

    await showSystemNotification("Neue Antwort", "/t1");

    expect(show).not.toHaveBeenCalled();
  });

  it("survives browsers that refuse the Notification constructor", async () => {
    stub({ hidden: true, focused: false, subscribed: false });
    const Refusing = vi.fn(() => {
      throw new TypeError("Illegal constructor");
    });
    vi.stubGlobal("Notification", Object.assign(Refusing, { permission: "granted" }));
    Object.defineProperty(navigator, "serviceWorker", {
      configurable: true,
      value: { getRegistration: vi.fn(async () => undefined) },
    });

    await expect(showSystemNotification("Neue Antwort", "/t1")).resolves.toBeUndefined();
    expect(Refusing).toHaveBeenCalled();
  });
});
