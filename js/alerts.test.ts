// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { setupAlerts } from "./alerts";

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

  it("hides success alerts after five seconds but keeps errors", () => {
    document.body.innerHTML = `
      <div id="alerts-container"><div class="cf-success cf-alert" role="status">Gespeichert</div></div>
      <div class="cf-error cf-alert" role="alert">Fehler</div>`;
    setupAlerts();

    vi.advanceTimersByTime(5300);

    expect(document.querySelector(".cf-success")).toBeNull();
    expect(document.querySelector(".cf-error")).not.toBeNull();
  });
});
