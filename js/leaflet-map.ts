import type { CircleMarker, Map as LeafletMap } from "leaflet";

const TILES = "https://tile.openstreetmap.de/{z}/{x}/{y}.png";
const ATTRIBUTION =
  'Kartendaten © <a href="https://www.openstreetmap.org/copyright">OpenStreetMap</a>-Mitwirkende, Bilddaten © <a href="https://www.openstreetmap.de/">OpenStreetMap Deutschland</a>';
const ZOOM = 13;

export type Position = [number, number];

export interface RenderedMap {
  map: LeafletMap;
  marker: CircleMarker;
}

export const renderMap = async (
  container: HTMLElement,
  position: Position,
  popup: HTMLElement | null,
): Promise<RenderedMap> => {
  const [{ default: L }] = await Promise.all([
    import("leaflet"),
    import("leaflet/dist/leaflet.css"),
  ]);

  container.hidden = false;

  const map = L.map(container).setView(position, ZOOM);
  L.tileLayer(TILES, { attribution: ATTRIBUTION, maxZoom: 18 }).addTo(map);

  const marker = L.circleMarker(position, { radius: 9 }).addTo(map);

  if (popup) {
    marker.bindPopup(popup);
  }

  return { map, marker };
};

export const moveMap = ({ map, marker }: RenderedMap, position: Position): void => {
  map.invalidateSize();
  marker.setLatLng(position);
  map.setView(position, ZOOM);
};
