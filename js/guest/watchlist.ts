import { announce } from "../announce";
import { fetchThreadEntry } from "../thread-entry";
import { sorted } from "../utils";
import { setWatched, watchedThreads, type Watched } from "./store";

interface Loaded {
  id: string;
  watched: Watched;
  entry: HTMLElement | null | undefined;
}

const ENTRIES = ":scope > article.cf-thread, :scope > .cf-watch-gone";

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

const focusTarget = (list: HTMLElement, neighbour: Element | null): HTMLElement => {
  const link =
    neighbour?.querySelector<HTMLElement>(".message-link") ??
    neighbour?.querySelector<HTMLElement>("a");
  if (link) return link;

  const empty = emptyNotice();
  empty.tabIndex = -1;
  list.append(empty);
  return empty;
};

const goneLine = (list: HTMLElement, store: Storage, { id, watched }: Loaded): HTMLElement => {
  const line = document.createElement("p");
  line.className = "cf-watch-gone";

  const subject = watched.subject || "Thread";

  const link = document.createElement("a");
  link.href = watched.url;
  link.textContent = subject;

  const context = document.createElement("span");
  context.className = "visually-hidden";
  context.textContent = `: ${subject}`;

  const button = document.createElement("button");
  button.type = "button";
  button.className = "cf-btn btn-link";
  button.append("nicht mehr merken", context);
  button.addEventListener("click", () => {
    const neighbour = line.nextElementSibling ?? line.previousElementSibling;

    setWatched(store, id, null);
    line.remove();
    focusTarget(list, list.querySelector(ENTRIES) ? neighbour : null).focus();
    announce("Thread nicht mehr gemerkt");
    document.dispatchEvent(new CustomEvent("cf:watch-changed"));
  });

  line.append(link, " (nicht mehr in der Übersicht, vielleicht archiviert) ", button);
  return line;
};

const failedLine = ({ watched }: Loaded): HTMLElement => {
  const line = document.createElement("p");
  line.className = "cf-watch-gone";

  const link = document.createElement("a");
  link.href = watched.url;
  link.textContent = watched.subject || "Thread";

  line.append(link, " (konnte nicht geladen werden)");
  return line;
};

export const setupWatchlist = async (list: HTMLElement, store: Storage): Promise<void> => {
  const entryUrl = list.dataset.entry;
  if (!entryUrl) return;

  const watched = [...watchedThreads(store)];
  const placeholder = list.querySelector(":scope > p.empty");

  if (placeholder) placeholder.textContent = "Merkliste wird geladen …";
  list.setAttribute("aria-busy", "true");

  const loaded = await Promise.all(
    watched.map(async ([id, entry]): Promise<Loaded> => ({
      id,
      watched: entry,
      entry: await fetchThreadEntry(entryUrl, id),
    })),
  );

  placeholder?.remove();
  list.removeAttribute("aria-busy");

  if (loaded.length === 0) {
    list.append(emptyNotice());
    return;
  }

  const present = sorted(
    loaded.flatMap(({ entry }) => (entry ? [entry] : [])),
    (a, b) => latest(b) - latest(a),
  );

  list.append(
    ...present,
    ...loaded.filter(({ entry }) => entry === null).map((l) => goneLine(list, store, l)),
    ...loaded.filter(({ entry }) => entry === undefined).map(failedLine),
  );

  announce(
    loaded.length === 1
      ? "1 gemerkter Thread geladen"
      : `${loaded.length} gemerkte Threads geladen`,
  );
};
