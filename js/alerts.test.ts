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

  it("keeps success alerts until they are closed", () => {
    document.body.innerHTML = `
      <div id="alerts-container"><div class="cf-success cf-alert" role="status">Gespeichert</div></div>`;
    setupAlerts();

    vi.advanceTimersByTime(60_000);

    expect(document.querySelector(".cf-success")).not.toBeNull();
  });
});
