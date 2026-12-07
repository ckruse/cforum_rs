// @vitest-environment happy-dom
import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";

import { setupModerationDialog } from "./moderation-dialog";

const THREAD = "https://forum.example.org/self/2024/nov/24/thema";

const icon = (action: string, label: string): string =>
  `<a class="icon-button" href="${THREAD}/1/${action}" title="${label}"><span class="visually-hidden">${label}</span></a>`;

const icons = (deleted: boolean): string =>
  deleted
    ? `<form method="post" action="${THREAD}/1/restore"><button type="submit" class="icon-button" title="wiederherstellen"></button></form>${icon("delete", "löschen")}`
    : icon("delete", "löschen") + icon("no-answer", "antworten verbieten");

const thread = (deleted: boolean): string => `
  <article class="cf-thread threadlist" id="t1">
    <header class="cf-message-header${deleted ? " deleted" : ""}" id="m1">
      <span class="message-icons">${icons(deleted)}</span>
      <a class="message-link" href="${THREAD}/1">Thema</a>
    </header>
  </article>`;

const liveList = (content: string): string =>
  `<div class="cf-thread-list" data-live-entry="/self/threads/:id/entry">${content}</div>`;

const page = (body: string): string => `
  <!doctype html><html><body>
    <div id="alerts-container"></div>
    ${body}
  </body></html>`;

const confirmPage = (error = false): string =>
  page(`
    <h1 id="moderate-title">Beitrag „Thema“ löschen</h1>
    ${error ? '<div class="cf-error cf-alert" role="alert">Es ist etwas schief gelaufen!</div>' : ""}
    <p id="moderate-details">Der Beitrag wird gelöscht.</p>
    <form class="cf-form" method="post" action="${THREAD}/1/delete" aria-labelledby="moderate-title" aria-describedby="moderate-details">
      <fieldset class="cf-cgroup${error ? " has-error" : ""}">
        <legend>Grund</legend>
        <label class="radio" for="reason-spam"><input id="reason-spam" name="reason" type="radio" value="spam"${error ? ' aria-invalid="true"' : ""}> Spam</label>
        <label class="radio" for="reason-custom"><input id="reason-custom" name="reason" type="radio" value="custom"${error ? ' aria-invalid="true"' : ""}> eigener Grund</label>
      </fieldset>
      <div class="cf-cgroup">
        <label for="custom_reason">Eigener Grund</label>
        <textarea id="custom_reason" name="custom_reason"></textarea>
      </div>
      <p class="form-actions">
        <button type="submit" class="cf-destructive-btn">Beitrag löschen</button>
        <a class="cf-btn" href="${THREAD}/1">abbrechen</a>
      </p>
    </form>`);

const settle = async (): Promise<void> => {
  for (let i = 0; i < 5; i++) await new Promise((resolve) => setTimeout(resolve, 0));
};

const announced = async (): Promise<string | null | undefined> => {
  await new Promise((resolve) => setTimeout(resolve, 60));
  return document.getElementById("live-region")?.textContent;
};

const trigger = (): HTMLAnchorElement =>
  document.querySelector<HTMLAnchorElement>('#m1 a[title="löschen"]')!;

const openDialog = async (): Promise<HTMLDialogElement> => {
  trigger().click();
  await settle();
  return document.querySelector<HTMLDialogElement>("dialog.cf-moderation-dialog")!;
};

const submitDialog = async (dialog: HTMLDialogElement): Promise<void> => {
  dialog.querySelector<HTMLButtonElement>('button[type="submit"]')!.click();
  await settle();
};

describe("moderation dialog", () => {
  beforeAll(() => setupModerationDialog());

  afterEach(() => {
    vi.restoreAllMocks();
    document.querySelector("dialog")?.remove();
  });

  it("opens the loaded form as labelled modal dialog", async () => {
    document.body.innerHTML = page(liveList(thread(false)));
    const fetch = vi.spyOn(globalThis, "fetch").mockResolvedValue(new Response(confirmPage()));

    const dialog = await openDialog();

    expect(fetch).toHaveBeenCalledWith(`${THREAD}/1/delete`, expect.anything());
    expect(dialog.open).toBe(true);
    expect(dialog.getAttribute("aria-labelledby")).toBe("moderate-title");
    expect(dialog.getAttribute("aria-describedby")).toBe("moderate-details");
    expect(dialog.querySelector("h2")!.textContent).toBe("Beitrag „Thema“ löschen");
    expect(document.activeElement).toBe(dialog.querySelector("#reason-spam"));
    expect(dialog.querySelector(".form-actions a")).toBeNull();
  });

  it("shows the custom reason only when it is chosen", async () => {
    document.body.innerHTML = page(liveList(thread(false)));
    vi.spyOn(globalThis, "fetch").mockResolvedValue(new Response(confirmPage()));

    const dialog = await openDialog();
    const textarea = dialog.querySelector<HTMLTextAreaElement>("#custom_reason")!;

    expect(textarea.closest<HTMLElement>(".cf-cgroup")!.hidden).toBe(true);

    const custom = dialog.querySelector<HTMLInputElement>("#reason-custom")!;
    custom.checked = true;
    custom.dispatchEvent(new Event("change", { bubbles: true }));

    expect(textarea.closest<HTMLElement>(".cf-cgroup")!.hidden).toBe(false);
    expect(textarea.required).toBe(true);
  });

  it("returns the focus to the trigger when cancelled", async () => {
    document.body.innerHTML = page(liveList(thread(false)));
    vi.spyOn(globalThis, "fetch").mockResolvedValue(new Response(confirmPage()));

    const dialog = await openDialog();
    const cancel = [...dialog.querySelectorAll("button")].find((b) => b.type === "button")!;
    cancel.click();
    await settle();

    expect(document.querySelector("dialog")).toBeNull();
    expect(document.activeElement).toBe(trigger());
  });

  it("runs the action and refreshes the thread from the entry endpoint", async () => {
    document.body.innerHTML = page(liveList(thread(false)));
    const fetch = vi
      .spyOn(globalThis, "fetch")
      .mockResolvedValueOnce(new Response(confirmPage()))
      .mockResolvedValueOnce(Response.json({ message: "Der Beitrag wurde gelöscht." }))
      .mockResolvedValueOnce(new Response(thread(true)));

    const dialog = await openDialog();
    dialog.querySelector<HTMLInputElement>("#reason-spam")!.checked = true;
    await submitDialog(dialog);

    const [, init] = fetch.mock.calls[1]!;
    expect(fetch.mock.calls[1]![0]).toBe(`${THREAD}/1/delete`);
    expect(init).toEqual(
      expect.objectContaining({
        method: "POST",
        headers: { accept: "application/json" },
      }),
    );
    expect(String(init!.body)).toContain("reason=spam");
    expect(fetch).toHaveBeenLastCalledWith("/self/threads/1/entry", expect.anything());
    expect(document.querySelector("dialog")).toBeNull();
    expect(document.getElementById("m1")!.classList.contains("deleted")).toBe(true);
    expect(document.activeElement?.getAttribute("title")).toBe("wiederherstellen");
    expect(document.querySelector("#alerts-container .cf-alert")).toBeNull();
    expect(await announced()).toBe("Der Beitrag wurde gelöscht.");
  });

  it("shows validation errors in the dialog", async () => {
    document.body.innerHTML = page(liveList(thread(false)));
    vi.spyOn(globalThis, "fetch")
      .mockResolvedValueOnce(new Response(confirmPage()))
      .mockResolvedValueOnce(new Response(confirmPage(true), { status: 422 }));

    const dialog = await openDialog();
    await submitDialog(dialog);

    expect(dialog.open).toBe(true);
    expect(dialog.querySelector('.cf-alert[role="alert"]')).not.toBeNull();
    expect(document.activeElement).toBe(dialog.querySelector("#reason-spam"));
  });

  it("opens the dialog with Space on toggle links with role button", async () => {
    document.body.innerHTML = page(liveList(thread(false)));
    const link = document.querySelector<HTMLAnchorElement>('#m1 a[title="antworten verbieten"]')!;
    link.setAttribute("role", "button");
    const fetch = vi.spyOn(globalThis, "fetch").mockResolvedValue(new Response(confirmPage()));

    const event = new KeyboardEvent("keydown", { key: " ", bubbles: true, cancelable: true });
    link.dispatchEvent(event);
    await settle();

    expect(event.defaultPrevented).toBe(true);
    expect(fetch).toHaveBeenCalledWith(`${THREAD}/1/no-answer`, expect.anything());
    expect(document.querySelector<HTMLDialogElement>("dialog.cf-moderation-dialog")?.open).toBe(
      true,
    );
  });

  it("leaves Space alone on plain links", () => {
    document.body.innerHTML = page(liveList(thread(false)));
    const event = new KeyboardEvent("keydown", { key: " ", bubbles: true, cancelable: true });
    trigger().dispatchEvent(event);

    expect(event.defaultPrevented).toBe(false);
  });

  it("follows the link when the form cannot be loaded", async () => {
    document.body.innerHTML = page(liveList(thread(false)));
    vi.spyOn(globalThis, "fetch").mockResolvedValue(new Response("", { status: 500 }));
    const assign = vi.spyOn(location, "assign").mockImplementation(() => {});

    trigger().click();
    await settle();

    expect(assign).toHaveBeenCalledWith(`${THREAD}/1/delete`);
    expect(document.querySelector("dialog")).toBeNull();
  });
});
