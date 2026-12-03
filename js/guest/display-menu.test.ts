// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { setupDisplayMenu } from "./display-menu";
import { readPrefs } from "./store";

const announce = vi.fn();

vi.mock("../announce", () => ({ announce: (...args: unknown[]) => announce(...args) }));

const form = (): HTMLFormElement => document.querySelector(".cf-display-menu") as HTMLFormElement;
const input = (name: string, value = "yes"): HTMLInputElement =>
  form().querySelector(`input[name="${name}"][value="${value}"]`) as HTMLInputElement;

const setup = (notification?: {
  permission: NotificationPermission;
  next?: NotificationPermission;
}) => {
  localStorage.clear();
  announce.mockClear();
  Reflect.deleteProperty(window, "Notification");

  if (notification) {
    vi.stubGlobal("Notification", {
      permission: notification.permission,
      requestPermission: vi.fn(async () => notification.next ?? notification.permission),
    });
  }

  document.body.innerHTML = `
    <ul id="main-nav-more" data-view-options="/view-options" data-watched="/watched"></ul>`;
  setupDisplayMenu(localStorage);
};

const box = (): HTMLInputElement | null =>
  form().querySelector<HTMLInputElement>('input[name="systemNotify"]');
const hint = (): string =>
  document.getElementById(box()?.getAttribute("aria-describedby") ?? "")?.textContent ?? "";

const check = async (): Promise<void> => {
  const target = box() as HTMLInputElement;
  target.checked = true;
  target.dispatchEvent(new Event("change"));
  await new Promise((resolve) => setTimeout(resolve, 0));
};

describe("setupDisplayMenu", () => {
  beforeEach(() => {
    localStorage.clear();
    document.cookie = "cf_readmode=nested";
    document.body.innerHTML = `
      <ul id="main-nav-more" data-view-options="/view-options" data-watched="/watched">
        <li class="cites"><a href="/cites">Zitate</a></li>
      </ul>`;
    setupDisplayMenu(localStorage);
  });

  afterEach(() => vi.restoreAllMocks());

  it("preselects the current choices", () => {
    expect(input("readmode", "nested").checked).toBe(true);
    expect(input("markNew").checked).toBe(true);
  });

  it("only reloads when nothing the server keeps changed", () => {
    const reload = vi.fn();
    vi.spyOn(window, "location", "get").mockReturnValue({ ...location, reload } as Location);

    input("hideRead").checked = true;
    const event = new SubmitEvent("submit", { cancelable: true });
    form().dispatchEvent(event);

    expect(readPrefs(localStorage).hideRead).toBe(true);
    expect(event.defaultPrevented).toBe(true);
    expect(reload).toHaveBeenCalled();

    input("readmode", "thread").checked = true;
    const submit = new SubmitEvent("submit", { cancelable: true });
    form().dispatchEvent(submit);
    expect(submit.defaultPrevented).toBe(false);
  });
});

describe("system notification choice", () => {
  afterEach(() => vi.unstubAllGlobals());

  it("is missing without the Notification API", () => {
    setup();

    expect(box()).toBeNull();
  });

  it("is labelled and described", () => {
    setup({ permission: "default" });

    expect(box()?.closest("label")?.textContent).toContain("Systemmitteilung");
    expect(hint()).toBe("Nur solange das Forum in einem Tab geöffnet ist.");
  });

  it("asks for permission and keeps the choice when granted", async () => {
    setup({ permission: "default", next: "granted" });
    await check();

    expect(Notification.requestPermission).toHaveBeenCalled();
    expect(box()?.checked).toBe(true);

    vi.spyOn(window, "location", "get").mockReturnValue({
      ...location,
      reload: vi.fn(),
    } as Location);
    form().dispatchEvent(new SubmitEvent("submit", { cancelable: true }));

    expect(readPrefs(localStorage).systemNotify).toBe(true);
  });

  it("explains blocked permissions and stays operable", async () => {
    setup({ permission: "default", next: "denied" });
    await check();

    expect(box()?.checked).toBe(false);
    expect(box()?.disabled).toBe(false);
    expect(hint()).toContain("blockiert");
    expect(announce).toHaveBeenCalledWith(expect.stringContaining("blockiert"));
  });
});
