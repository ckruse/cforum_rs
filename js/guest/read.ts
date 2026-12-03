import { observePostings } from "../nested-mark-read";
import { readMessages, recordRead, type Visit } from "./store";

const HEADER = ".cf-message-header[id]";
const READ_STATUS = "guest-read-status";
const ID = /(?:^|-)m(\d+)$/;

export interface ReadState {
  isRead: (header: Element) => boolean;
  isKnown: (header: Element) => boolean;
  decorate: (root: ParentNode) => void;
  record: (ids: Iterable<string>) => void;
}

export const messageIdOf = (header: Element): string | undefined => ID.exec(header.id)?.[1];

export const createdAtOf = (header: Element): number | undefined => {
  const value = Date.parse(header.querySelector("time[datetime]")?.getAttribute("datetime") ?? "");
  return Number.isNaN(value) ? undefined : value;
};

const markVisited = (header: Element): void => {
  if (header.querySelector(`.${READ_STATUS}`)) return;

  header.classList.add("visited");

  const text = document.createElement("span");
  text.className = `visually-hidden ${READ_STATUS}`;
  text.textContent = " (gelesen)";
  header.querySelector(":scope > .message-link")?.append(text);
};

export const createReadState = (store: Storage, visit: Visit): ReadState => {
  const read = readMessages(store);

  const isRead = (header: Element): boolean => {
    const id = messageIdOf(header);
    return id !== undefined && read.has(id);
  };

  const isKnown = (header: Element): boolean => {
    if (isRead(header)) return true;

    const created = createdAtOf(header);
    return created !== undefined && created < visit.first;
  };

  const decorate = (root: ParentNode): void => {
    for (const header of root.querySelectorAll(HEADER)) {
      if (isRead(header)) markVisited(header);
    }
  };

  const record = (ids: Iterable<string>): void => {
    const fresh = [...ids].filter((id) => !read.has(id));
    if (fresh.length === 0) return;

    const now = Date.now();
    recordRead(store, fresh, now);

    for (const id of fresh) {
      read.set(id, now);

      for (const header of [
        document.getElementById(`m${id}`),
        document.getElementById(`tree-m${id}`),
      ]) {
        if (header?.matches(HEADER)) markVisited(header);
      }
    }
  };

  return { isRead, isKnown, decorate, record };
};

const postingIds = (root: ParentNode): string[] =>
  [...root.querySelectorAll<HTMLElement>("article.cf-thread-message[id]")].flatMap(
    (posting) => messageIdOf(posting) ?? [],
  );

export const setupReadTracking = (state: ReadState): void => {
  for (const list of document.querySelectorAll<HTMLElement>(".cf-thread-list")) {
    state.decorate(list);

    new MutationObserver(() => state.decorate(list)).observe(list, {
      childList: true,
      subtree: true,
    });
  }

  document.addEventListener("cf:thread-replaced", () => {
    const tree = document.getElementById("thread-tree");
    if (tree) state.decorate(tree);
  });

  const nested = document.querySelector<HTMLElement>(".cf-thread-nested");

  if (!nested) {
    state.record(postingIds(document));
    return;
  }

  if (!("IntersectionObserver" in window)) return;

  observePostings(nested, (ids) => {
    state.record(ids);
    return Promise.resolve("ok");
  });
};
