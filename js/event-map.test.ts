// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from "vitest";

import { setupEventMaps } from "./event-map";
import { renderMap } from "./leaflet-map";

vi.mock("./leaflet-map", () => ({ renderMap: vi.fn(async () => ({})) }));

const setup = (attributes: string): void => {
  document.body.innerHTML = `
    <section>
      <p><a href="https://www.openstreetmap.org/">Auf Karte öffnen</a></p>
      <div class="cf-event-map" hidden data-event-map ${attributes} data-name="Treffen"></div>
    </section>`;

  setupEventMaps();
};

describe("event map", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
    vi.mocked(renderMap).mockClear();
  });

  it("renders the stored coordinates without asking a geocoder", async () => {
    const fetch = vi.fn();
    vi.stubGlobal("fetch", fetch);
    setup('data-latitude="-31.6333" data-longitude="-60.7" data-location="Santa Fe"');

    document.querySelector("button")?.click();

    await vi.waitFor(() => {
      expect(document.querySelector(".cf-event-map-status")?.textContent).toBe("Karte geladen.");
    });

    const container = document.querySelector<HTMLElement>("[data-event-map]")!;

    expect(renderMap).toHaveBeenCalledWith(container, [-31.6333, -60.7], expect.any(HTMLElement));
    expect(container.getAttribute("aria-label")).toBe("Karte: Santa Fe");
    expect(fetch).not.toHaveBeenCalled();
    expect(document.querySelector("button")).toBeNull();
  });

  it("labels the map with the event name when there is no location", async () => {
    setup('data-latitude="52.1" data-longitude="7.3" data-location=""');

    document.querySelector("button")?.click();

    await vi.waitFor(() => {
      expect(document.querySelector("[data-event-map]")?.getAttribute("aria-label")).toBe(
        "Karte: Treffen",
      );
    });
  });

  it("offers no button without valid coordinates", () => {
    setup('data-latitude="" data-longitude="abc"');

    expect(document.querySelector("button")).toBeNull();
  });

  it("re-enables the button when the map cannot be loaded", async () => {
    vi.mocked(renderMap).mockRejectedValueOnce(new Error("offline"));
    setup('data-latitude="52.1" data-longitude="7.3"');

    const button = document.querySelector("button")!;
    button.click();

    await vi.waitFor(() => {
      expect(document.querySelector(".cf-event-map-status")?.textContent).toBe(
        "Die Karte konnte nicht geladen werden.",
      );
    });
    expect(button.disabled).toBe(false);
  });
});
