import { report } from "./error-reporting";
import { type Position, renderMap } from "./leaflet-map";
import { eventMapSelector } from "./selectors";

export const readPosition = (container: HTMLElement): Position | null => {
  const latitude = Number(container.dataset.latitude);
  const longitude = Number(container.dataset.longitude);

  if (!container.dataset.latitude || !container.dataset.longitude) {
    return null;
  }

  return Number.isFinite(latitude) && Number.isFinite(longitude) ? [latitude, longitude] : null;
};

const popupContent = (name: string, location: string): HTMLElement => {
  const content = document.createElement("p");
  const title = document.createElement("strong");

  title.textContent = name;
  content.append(title);

  if (location) {
    content.append(document.createElement("br"), location);
  }

  return content;
};

const showMap = async (
  container: HTMLElement,
  position: Position,
  button: HTMLButtonElement,
  status: HTMLElement,
): Promise<void> => {
  const location = container.dataset.location ?? "";
  const name = container.dataset.name ?? "";

  button.disabled = true;
  status.textContent = "Karte wird geladen …";

  container.setAttribute("role", "region");
  container.setAttribute("aria-label", `Karte: ${location || name}`);

  await renderMap(container, position, popupContent(name, location));

  status.textContent = "Karte geladen.";
  button.remove();
  container.focus();
};

export const setupEventMaps = (): void => {
  for (const container of document.querySelectorAll<HTMLElement>(eventMapSelector)) {
    const position = readPosition(container);

    if (!position) {
      continue;
    }

    const button = document.createElement("button");
    const status = document.createElement("p");

    button.type = "button";
    button.className = "cf-btn";
    button.textContent = "Karte anzeigen";

    status.className = "cf-event-map-status";
    status.setAttribute("aria-live", "polite");

    container.before(button, status);

    button.addEventListener("click", () => {
      showMap(container, position, button, status).catch((error: unknown) => {
        button.disabled = false;
        status.textContent = "Die Karte konnte nicht geladen werden.";
        report(error);
      });
    });
  }
};
