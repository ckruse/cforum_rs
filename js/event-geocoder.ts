import { report } from "./error-reporting";
import { type Position, type RenderedMap, moveMap, renderMap } from "./leaflet-map";
import { eventGeocoderSelector } from "./selectors";

const GEOCODER = "https://nominatim.openstreetmap.org/search";
const RESULTS = 5;
const PRECISION = 6;
const SAME_POSITION = 10 ** -PRECISION;
const HIT_NAME = "geocoder_hit";

interface Place {
  lat: string;
  lon: string;
  name?: string;
  display_name: string;
}

export interface Hit {
  position: Position;
  name: string;
  detail: string;
}

export const splitLabel = (
  name: string | undefined,
  label: string,
): Pick<Hit, "name" | "detail"> => {
  if (name && label.startsWith(`${name}, `)) {
    return { name, detail: label.slice(name.length + 2) };
  }

  if (name) {
    return { name, detail: label === name ? "" : label };
  }

  const comma = label.indexOf(", ");

  return comma < 0
    ? { name: label, detail: "" }
    : { name: label.slice(0, comma), detail: label.slice(comma + 2) };
};

export const search = async (query: string): Promise<Hit[]> => {
  const url = new URL(GEOCODER);
  url.search = new URLSearchParams({
    format: "jsonv2",
    limit: String(RESULTS),
    q: query,
  }).toString();

  const response = await fetch(url, {
    headers: { Accept: "application/json", "Accept-Language": "de" },
  });

  if (!response.ok) {
    throw new Error(`geocoder responded with ${response.status}`);
  }

  const places = (await response.json()) as Place[];

  return places
    .map((place): Hit => ({
      position: [Number(place.lat), Number(place.lon)],
      ...splitLabel(place.name, place.display_name),
    }))
    .filter(({ position }) => position.every(Number.isFinite));
};

const parseCoordinate = (value: string): number | null => {
  const trimmed = value.trim().replace(",", ".");
  const number = Number(trimmed);

  return trimmed && Number.isFinite(number) ? number : null;
};

const samePosition = ([a, b]: Position, [c, d]: Position): boolean =>
  Math.abs(a - c) < SAME_POSITION && Math.abs(b - d) < SAME_POSITION;

const field = (id: string | undefined): HTMLInputElement | null =>
  id ? document.querySelector<HTMLInputElement>(`#${CSS.escape(id)}`) : null;

const button = (label: string): HTMLButtonElement => {
  const element = document.createElement("button");

  element.type = "button";
  element.className = "cf-btn";
  element.textContent = label;

  return element;
};

const span = (className: string, text: string): HTMLSpanElement => {
  const element = document.createElement("span");

  element.className = className;
  element.textContent = text;

  return element;
};

export class EventGeocoder {
  readonly searchButton = button("Auf Karte suchen");
  readonly removeButton = button("Koordinaten entfernen");
  readonly status = document.createElement("p");
  readonly hits = document.createElement("fieldset");
  readonly preview = document.createElement("div");

  private readonly legend = document.createElement("legend");
  private found: Hit[] = [];
  private chosen: Hit | null = null;
  private rendered: RenderedMap | null = null;

  constructor(
    root: HTMLElement,
    private readonly location: HTMLInputElement,
    private readonly latitude: HTMLInputElement,
    private readonly longitude: HTMLInputElement,
    private readonly find: (query: string) => Promise<Hit[]> = search,
  ) {
    const searchRow = document.createElement("div");
    const results = document.createElement("div");

    searchRow.className = "cf-event-geocoder-search";
    location.replaceWith(searchRow);
    searchRow.append(location, this.searchButton);

    this.status.className = "cf-event-map-status";
    this.status.setAttribute("aria-live", "polite");

    this.hits.className = "cf-event-hits";
    this.hits.hidden = true;

    this.preview.className = "cf-event-map";
    this.preview.hidden = true;
    this.preview.setAttribute("role", "region");
    this.preview.setAttribute("aria-label", "Kartenvorschau");

    results.className = "cf-event-geocoder-results";
    results.append(this.hits, this.preview);

    const resultsSlot = root.querySelector("[data-event-geocoder-results]") ?? root;
    const actionsSlot = root.querySelector("[data-event-geocoder-actions]") ?? root;

    resultsSlot.append(this.status, results);
    actionsSlot.append(this.removeButton);

    this.searchButton.addEventListener("click", () => {
      this.lookup().catch((error: unknown) => {
        this.searchButton.disabled = false;
        this.status.textContent = "Die Suche ist fehlgeschlagen.";
        report(error);
      });
    });

    this.hits.addEventListener("change", (event) => {
      const index = Number((event.target as HTMLInputElement).value);
      const hit = this.found[index];

      if (hit) {
        this.choose(hit);
      }
    });

    for (const input of [latitude, longitude]) {
      input.addEventListener("input", () => this.updateRemoveButton());
      input.addEventListener("change", () => this.syncFromFields());
    }

    this.removeButton.addEventListener("click", () => this.clear());

    this.updateRemoveButton();

    const position = this.position();

    if (position) {
      this.show(position);
    }
  }

  async lookup(): Promise<void> {
    const query = this.location.value.trim();

    if (!query) {
      this.status.textContent = "Bitte geben Sie zuerst einen Ort ein.";
      this.location.focus();
      return;
    }

    this.searchButton.disabled = true;
    this.status.textContent = "Suche läuft …";

    const hits = await this.find(query);

    this.searchButton.disabled = false;

    if (document.activeElement === document.body) {
      this.searchButton.focus();
    }

    this.renderHits(query, hits);

    if (hits.length === 0) {
      this.status.textContent = "Keine Treffer gefunden.";
      return;
    }

    this.status.textContent =
      hits.length === 1 ? "Ein Treffer gefunden." : `${hits.length} Treffer gefunden.`;
    this.hits.querySelector("input")?.focus();
  }

  choose(hit: Hit): void {
    const [latitude, longitude] = hit.position.map((value) => value.toFixed(PRECISION));

    this.chosen = hit;
    this.latitude.value = latitude ?? "";
    this.longitude.value = longitude ?? "";
    this.status.textContent = `Koordinaten übernommen: ${latitude}, ${longitude}`;

    this.updateRemoveButton();
    this.show(hit.position, hit.name);
  }

  clear(): void {
    this.latitude.value = "";
    this.longitude.value = "";
    this.unchoose();
    this.hide();
    this.updateRemoveButton();
    this.status.textContent = "Koordinaten entfernt.";
    this.latitude.focus();
  }

  private renderHits(query: string, hits: Hit[]): void {
    this.found = hits;
    this.chosen = null;

    this.legend.textContent =
      hits.length === 1 ? `Ein Treffer für „${query}“` : `${hits.length} Treffer für „${query}“`;

    const items = hits.map((hit, index) => {
      const label = document.createElement("label");
      const radio = document.createElement("input");

      radio.type = "radio";
      radio.name = HIT_NAME;
      radio.value = String(index);

      label.className = "cf-event-hit";
      label.append(radio, span("cf-event-hit-name", hit.name));

      if (hit.detail) {
        label.append(span("cf-event-hit-detail", hit.detail));
      }

      return label;
    });

    this.hits.replaceChildren(this.legend, ...items);
    this.hits.hidden = hits.length === 0;
  }

  private syncFromFields(): void {
    this.updateRemoveButton();

    if (!this.latitude.value.trim() && !this.longitude.value.trim()) {
      this.unchoose();
      this.hide();
      return;
    }

    const position = this.position();

    if (!position) {
      return;
    }

    if (this.chosen && !samePosition(this.chosen.position, position)) {
      this.unchoose();
    }

    this.show(position, this.chosen?.name);
  }

  private unchoose(): void {
    this.chosen = null;

    for (const radio of this.hits.querySelectorAll<HTMLInputElement>("input")) {
      radio.checked = false;
    }
  }

  private updateRemoveButton(): void {
    this.removeButton.hidden = !this.latitude.value.trim() && !this.longitude.value.trim();
  }

  private position(): Position | null {
    const latitude = parseCoordinate(this.latitude.value);
    const longitude = parseCoordinate(this.longitude.value);

    if (latitude === null || longitude === null) {
      return null;
    }

    return Math.abs(latitude) <= 90 && Math.abs(longitude) <= 180 ? [latitude, longitude] : null;
  }

  private show(position: Position, name?: string): void {
    this.preview.setAttribute("aria-label", name ? `Kartenvorschau: ${name}` : "Kartenvorschau");

    this.render(position).catch((error: unknown) => {
      this.status.textContent = "Die Karte konnte nicht geladen werden.";
      report(error);
    });
  }

  private async render(position: Position): Promise<void> {
    if (this.rendered) {
      this.preview.hidden = false;
      moveMap(this.rendered, position);
      return;
    }

    this.rendered = await renderMap(this.preview, position, null);
  }

  private hide(): void {
    this.preview.hidden = true;
  }
}

export const setupEventGeocoders = (): EventGeocoder[] =>
  [...document.querySelectorAll<HTMLElement>(eventGeocoderSelector)].flatMap((root) => {
    const location = field(root.dataset.locationField);
    const latitude = field(root.dataset.latitudeField);
    const longitude = field(root.dataset.longitudeField);

    return location && latitude && longitude
      ? [new EventGeocoder(root, location, latitude, longitude)]
      : [];
  });
