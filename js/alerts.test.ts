// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { setupAlerts, showNotice } from "./alerts";

describe("alerts", () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => vi.useRealTimers());

  it("removes an alert via its close button", () => {
    document.body.innerHTML = `<div class="cf-error cf-alert" role="alert">Fehler</div>`;
    setupAlerts();

    document.querySelector<HTMLButtonElement>(".cf-alert .close")!.click();
    vi.advanceTimersByTime(300);

    expect(document.querySelector(".cf-alert")).toBeNull();
  });

  it("keeps success alerts until the next interaction elsewhere", () => {
    document.body.innerHTML = `
      <div id="alerts-container"><div class="cf-success cf-alert" role="status">Gespeichert</div></div>`;
    setupAlerts();

    vi.advanceTimersByTime(60_000);
    expect(document.querySelector(".cf-success")).not.toBeNull();

    document.body.dispatchEvent(new Event("pointerdown", { bubbles: true }));
    vi.advanceTimersByTime(300);

    expect(document.querySelector(".cf-success")).toBeNull();
  });

  it("replaces success alerts by notices which outlast key presses", () => {
    document.body.innerHTML = `
      <div id="alerts-container"><div class="cf-success cf-alert" role="status">Gespeichert</div></div>`;
    setupAlerts();

    showNotice("Neue Antwort", "/m1");
    document.body.dispatchEvent(new KeyboardEvent("keydown", { key: "Tab", bubbles: true }));
    vi.advanceTimersByTime(300);

    expect([...document.querySelectorAll(".cf-alert")].map((alert) => alert.textContent)).toEqual([
      "Neue Antwort",
    ]);
  });
});
