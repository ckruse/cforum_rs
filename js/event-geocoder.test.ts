// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from "vitest";

import { EventGeocoder, type Hit, search, splitLabel } from "./event-geocoder";
import { moveMap, renderMap } from "./leaflet-map";

vi.mock("./leaflet-map", () => ({
  renderMap: vi.fn(async () => ({})),
  moveMap: vi.fn(),
}));

const emden: Hit = {
  position: [53.367, 7.206],
  name: "Emden",
  detail: "Niedersachsen, Deutschland",
};
const emdenUsa: Hit = {
  position: [40.2984, -89.4859],
  name: "Emden",
  detail: "Logan County, Illinois, Vereinigte Staaten von Amerika",
};

const input = (id: string) => document.querySelector<HTMLInputElement>(`#${id}`)!;

const setup = (
  find: (query: string) => Promise<Hit[]>,
  { location = "Emden", latitude = "", longitude = "" } = {},
) => {
  document.body.innerHTML = `
    <fieldset data-event-geocoder>
      <div><input id="location" value="${location}"></div>
      <div data-event-geocoder-results></div>
      <input id="latitude" value="${latitude}">
      <input id="longitude" value="${longitude}">
      <div data-event-geocoder-actions></div>
    </fieldset>`;

  const geocoder = new EventGeocoder(
    document.querySelector<HTMLElement>("[data-event-geocoder]")!,
    input("location"),
    input("latitude"),
    input("longitude"),
    find,
  );

  return { geocoder, latitude: input("latitude"), longitude: input("longitude") };
};

const radios = () => [...document.querySelectorAll<HTMLInputElement>(".cf-event-hit input")];

const pick = (index: number): void => {
  const radio = radios()[index]!;

  radio.checked = true;
  radio.dispatchEvent(new Event("change", { bubbles: true }));
};

const typeInto = (field: HTMLInputElement, value: string): void => {
  field.value = value;
  field.dispatchEvent(new Event("input", { bubbles: true }));
  field.dispatchEvent(new Event("change", { bubbles: true }));
};

describe("EventGeocoder", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
    vi.mocked(renderMap).mockClear();
    vi.mocked(moveMap).mockClear();
  });

  it("puts the search button next to the location field", () => {
    const { geocoder } = setup(async () => []);
    const row = document.querySelector(".cf-event-geocoder-search")!;

    expect([...row.children]).toEqual([input("location"), geocoder.searchButton]);
    expect(geocoder.searchButton.textContent).toBe("Auf Karte suchen");
  });

  it("lists hits as radios with name and detail and focuses the first one", async () => {
    const find = vi.fn(async () => [emden, emdenUsa]);
    const { geocoder } = setup(find);

    await geocoder.lookup();

    expect(find).toHaveBeenCalledWith("Emden");
    expect(geocoder.hits.hidden).toBe(false);
    expect(geocoder.hits.querySelector("legend")?.textContent).toBe("2 Treffer für „Emden“");
    expect(
      [...document.querySelectorAll(".cf-event-hit")].map((hit) => [
        hit.querySelector(".cf-event-hit-name")?.textContent,
        hit.querySelector(".cf-event-hit-detail")?.textContent,
      ]),
    ).toEqual([
      ["Emden", "Niedersachsen, Deutschland"],
      ["Emden", "Logan County, Illinois, Vereinigte Staaten von Amerika"],
    ]);
    expect(geocoder.status.textContent).toBe("2 Treffer gefunden.");
    expect(document.activeElement).toBe(radios()[0]);
  });

  it("takes over the chosen hit, keeps the list and shows the map", async () => {
    const { geocoder, latitude, longitude } = setup(async () => [emden, emdenUsa]);

    await geocoder.lookup();
    pick(1);

    expect(latitude.value).toBe("40.298400");
    expect(longitude.value).toBe("-89.485900");
    expect(geocoder.hits.hidden).toBe(false);
    expect(radios()[1]!.checked).toBe(true);
    expect(geocoder.status.textContent).toBe("Koordinaten übernommen: 40.298400, -89.485900");
    expect(geocoder.preview.getAttribute("aria-label")).toBe("Kartenvorschau: Emden");
    expect(geocoder.removeButton.hidden).toBe(false);

    await vi.waitFor(() => {
      expect(renderMap).toHaveBeenCalledWith(geocoder.preview, emdenUsa.position, null);
    });

    pick(0);

    expect(renderMap).toHaveBeenCalledTimes(1);
    expect(moveMap).toHaveBeenCalledWith({}, emden.position);
  });

  it("shows the map right away for stored coordinates", async () => {
    const { geocoder } = setup(async () => [], { latitude: "53,367", longitude: "7.206" });

    await vi.waitFor(() => {
      expect(renderMap).toHaveBeenCalledWith(geocoder.preview, [53.367, 7.206], null);
    });
    expect(geocoder.removeButton.hidden).toBe(false);
  });

  it("follows typed coordinates and drops a hit that no longer matches", async () => {
    const { geocoder, latitude, longitude } = setup(async () => [emden]);

    await geocoder.lookup();
    pick(0);
    await vi.waitFor(() => expect(renderMap).toHaveBeenCalledTimes(1));

    typeInto(latitude, "53.4");

    expect(radios()[0]!.checked).toBe(false);
    expect(moveMap).toHaveBeenCalledWith({}, [53.4, 7.206]);

    typeInto(latitude, "");
    typeInto(longitude, "");

    expect(geocoder.preview.hidden).toBe(true);
    expect(geocoder.removeButton.hidden).toBe(true);
  });

  it("leaves the map alone for invalid coordinates", async () => {
    const { latitude } = setup(async () => [], { latitude: "53.367", longitude: "7.206" });

    await vi.waitFor(() => expect(renderMap).toHaveBeenCalledTimes(1));
    typeInto(latitude, "95");

    expect(moveMap).not.toHaveBeenCalled();
  });

  it("removes the coordinates", async () => {
    const { geocoder, latitude, longitude } = setup(async () => [emden]);

    await geocoder.lookup();
    pick(0);
    geocoder.removeButton.click();

    expect(latitude.value).toBe("");
    expect(longitude.value).toBe("");
    expect(radios()[0]!.checked).toBe(false);
    expect(geocoder.preview.hidden).toBe(true);
    expect(geocoder.removeButton.hidden).toBe(true);
    expect(geocoder.status.textContent).toBe("Koordinaten entfernt.");
    expect(document.activeElement).toBe(latitude);
  });

  it("hides the remove button without coordinates", () => {
    const { geocoder } = setup(async () => []);

    expect(geocoder.removeButton.hidden).toBe(true);
  });

  it("asks for a location first", async () => {
    const find = vi.fn(async () => [emden]);
    const { geocoder } = setup(find, { location: "  " });

    await geocoder.lookup();

    expect(find).not.toHaveBeenCalled();
    expect(geocoder.status.textContent).toBe("Bitte geben Sie zuerst einen Ort ein.");
    expect(document.activeElement).toBe(input("location"));
  });

  it("announces when nothing was found", async () => {
    const { geocoder } = setup(async () => []);

    await geocoder.lookup();

    expect(geocoder.status.textContent).toBe("Keine Treffer gefunden.");
    expect(geocoder.hits.hidden).toBe(true);
  });

  it("announces a failed search and re-enables the button", async () => {
    const { geocoder } = setup(async () => {
      throw new Error("offline");
    });

    geocoder.searchButton.click();

    await vi.waitFor(() => {
      expect(geocoder.status.textContent).toBe("Die Suche ist fehlgeschlagen.");
    });
    expect(geocoder.searchButton.disabled).toBe(false);
  });
});

describe("splitLabel", () => {
  it("strips the name from the display name", () => {
    expect(splitLabel("Emden", "Emden, Niedersachsen, Deutschland")).toEqual({
      name: "Emden",
      detail: "Niedersachsen, Deutschland",
    });
  });

  it("keeps the whole display name when it does not start with the name", () => {
    expect(splitLabel("Rathaus", "12, Hauptstraße, Emden")).toEqual({
      name: "Rathaus",
      detail: "12, Hauptstraße, Emden",
    });
  });

  it("splits at the first comma without a name", () => {
    expect(splitLabel(undefined, "Emden, Niedersachsen")).toEqual({
      name: "Emden",
      detail: "Niedersachsen",
    });
    expect(splitLabel("", "Emden")).toEqual({ name: "Emden", detail: "" });
  });
});

describe("search", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("asks nominatim for several places and maps them to hits", async () => {
    const fetch = vi.fn(
      async () =>
        new Response(
          JSON.stringify([
            {
              lat: "53.367",
              lon: "7.206",
              name: "Emden",
              display_name: "Emden, Niedersachsen, Deutschland",
            },
          ]),
          { status: 200 },
        ),
    );
    vi.stubGlobal("fetch", fetch);

    expect(await search("Emden")).toEqual([emden]);

    const url = new URL(String((fetch.mock.calls[0] as unknown[])[0]));

    expect(url.origin).toBe("https://nominatim.openstreetmap.org");
    expect(url.searchParams.get("q")).toBe("Emden");
    expect(url.searchParams.get("limit")).toBe("5");
  });

  it("fails on error responses", async () => {
    vi.stubGlobal(
      "fetch",
      vi.fn(async () => new Response("", { status: 503 })),
    );

    await expect(search("Emden")).rejects.toThrow("geocoder responded with 503");
  });
});
