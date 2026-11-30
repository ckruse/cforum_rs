import { report } from "./error-reporting";
import { eventMapSelector } from "./selectors";

const TILES = "https://tile.openstreetmap.de/{z}/{x}/{y}.png";
const GEOCODER = "https://nominatim.openstreetmap.org/search";
const ATTRIBUTION =
  'Kartendaten © <a href="https://www.openstreetmap.org/copyright">OpenStreetMap</a>-Mitwirkende, Bilddaten © <a href="https://www.openstreetmap.de/">OpenStreetMap Deutschland</a>';

interface Place {
  lat: string;
  lon: string;
}

export const geocode = async (location: string): Promise<[number, number] | null> => {
  const url = new URL(GEOCODER);
  url.search = new URLSearchParams({ format: "jsonv2", limit: "1", q: location }).toString();

  const response = await fetch(url, { headers: { Accept: "application/json" } });

  if (!response.ok) {
    throw new Error(`geocoder responded with ${response.status}`);
  }

  const [place] = (await response.json()) as Place[];

  return place ? [Number(place.lat), Number(place.lon)] : null;
};

const popupContent = (name: string, location: string): HTMLElement => {
  const content = document.createElement("p");
  const title = document.createElement("strong");

  title.textContent = name;
  content.append(title, document.createElement("br"), location);

  return content;
};

const showMap = async (
  container: HTMLElement,
  button: HTMLButtonElement,
  status: HTMLElement,
): Promise<void> => {
  const location = container.dataset.location ?? "";
  const name = container.dataset.name ?? "";

  button.disabled = true;
  status.textContent = "Karte wird geladen …";

  const position = await geocode(location);

  if (!position) {
    button.remove();
    status.textContent = "Der Ort konnte nicht auf der Karte gefunden werden.";
    return;
  }

  const [{ default: L }] = await Promise.all([
    import("leaflet"),
    import("leaflet/dist/leaflet.css"),
  ]);

  container.hidden = false;
  container.setAttribute("role", "region");
  container.setAttribute("aria-label", `Karte: ${location}`);

  const map = L.map(container).setView(position, 13);

  L.tileLayer(TILES, { attribution: ATTRIBUTION, maxZoom: 18 }).addTo(map);
  L.circleMarker(position, { radius: 9 }).addTo(map).bindPopup(popupContent(name, location));

  status.textContent = "Karte geladen.";
  button.remove();
  container.focus();
};

export const setupEventMaps = (): void => {
  for (const container of document.querySelectorAll<HTMLElement>(eventMapSelector)) {
    const button = document.createElement("button");
    const status = document.createElement("p");

    button.type = "button";
    button.className = "cf-btn";
    button.textContent = "Karte anzeigen";

    status.className = "cf-event-map-status";
    status.setAttribute("aria-live", "polite");

    container.before(button, status);

    button.addEventListener("click", () => {
      showMap(container, button, status).catch((error: unknown) => {
        button.disabled = false;
        status.textContent = "Die Karte konnte nicht geladen werden.";
        report(error);
      });
    });
  }
};
