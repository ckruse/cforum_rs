// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from "vitest";

import { setupEventMaps } from "./event-map";

const setup = (): void => {
  document.body.innerHTML = `
    <section>
      <p><a href="https://www.openstreetmap.org/search?query=Nirgendwo">Auf Karte öffnen</a></p>
      <div class="cf-event-map" hidden data-event-map data-location="Nirgendwo" data-name="Treffen"></div>
    </section>`;

  setupEventMaps();
};

describe("event map", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("announces when the location cannot be found", async () => {
    vi.stubGlobal("fetch", vi.fn().mockResolvedValue(new Response("[]", { status: 200 })));
    setup();

    document.querySelector("button")?.click();

    await vi.waitFor(() => {
      expect(document.querySelector(".cf-event-map-status")?.textContent).toBe(
        "Der Ort konnte nicht auf der Karte gefunden werden.",
      );
    });
    expect(document.querySelector("button")).toBeNull();
  });
});
