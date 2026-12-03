import { announce } from "../announce";
import { fetchThreadEntry } from "../thread-entry";
import { setWatched, watchedThreads, type Watched } from "./store";

interface Loaded {
  id: string;
  watched: Watched;
  entry: HTMLElement | null | undefined;
}

const latest = (entry: HTMLElement): number =>
  Math.max(
    0,
    ...[...entry.querySelectorAll("time[datetime]")].map(
      (time) => Date.parse(time.getAttribute("datetime") ?? "") || 0,
    ),
  );

const emptyNotice = (): HTMLElement => {
  const empty = document.createElement("p");
  empty.className = "empty";
  empty.textContent = "Sie haben sich noch keine Threads gemerkt.";
  return empty;
};

const goneLine = (store: Storage, { id, watched }: Loaded): HTMLElement => {
  const line = document.createElement("p");
  line.className = "cf-watch-gone";

  const link = document.createElement("a");
  link.href = watched.url;
  link.textContent = watched.subject || "Thread";

  const button = document.createElement("button");
  button.type = "button";
  button.className = "cf-btn btn-link";
  button.textContent = "nicht mehr merken";
  button.addEventListener("click", () => {
    setWatched(store, id, null);
    line.remove();
    announce("Thread nicht mehr gemerkt");
    document.dispatchEvent(new CustomEvent("cf:watch-changed"));
  });

  line.append(link, " (nicht mehr in der Übersicht, vielleicht archiviert) ", button);
  return line;
};

export const setupWatchlist = async (list: HTMLElement, store: Storage): Promise<void> => {
  const entryUrl = list.dataset.entry;
  if (!entryUrl) return;

  const watched = [...watchedThreads(store)];

  const loaded = await Promise.all(
    watched.map(async ([id, entry]): Promise<Loaded> => ({
      id,
      watched: entry,
      entry: await fetchThreadEntry(entryUrl, id),
    })),
  );

  list.querySelector(":scope > p.empty")?.remove();

  if (loaded.length === 0) {
    list.append(emptyNotice());
    return;
  }

  const present = loaded
    .flatMap(({ entry }) => (entry ? [entry] : []))
    .toSorted((a, b) => latest(b) - latest(a));

  list.append(...present, ...loaded.filter(({ entry }) => !entry).map((l) => goneLine(store, l)));
};
