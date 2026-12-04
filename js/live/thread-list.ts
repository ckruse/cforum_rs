import { showScore, type Score } from "../message-voting";
import { fetchThreadEntry } from "../thread-entry";
import { getDocument } from "../utils";
import { onStatus, resyncWhenVisible, subscribe, type LiveFrame } from "./connection";
import { markFavicon } from "./favicon";
import { captureFocus, focusNeighbour, restoreFocus } from "./focus";
import { headerIds, markNew, newIds, restoreMarks } from "./markers";

const MAX_JITTER = 1500;

interface Change {
  answered: boolean;
  newThread: boolean;
}

const threads = (list: Element): HTMLElement[] => [
  ...list.querySelectorAll<HTMLElement>(":scope > article.cf-thread"),
];

const insertEntry = (list: HTMLElement, entry: HTMLElement, position: string): void => {
  list.querySelector(":scope > p.empty")?.remove();

  if (position === "bottom") {
    list.append(entry);
    return;
  }

  if (entry.classList.contains("sticky")) {
    list.prepend(entry);
    return;
  }

  const firstNormal = threads(list).find((thread) => !thread.classList.contains("sticky"));

  if (firstNormal) {
    firstNormal.before(entry);
  } else {
    list.append(entry);
  }
};

const setupRefreshFallback = (list: HTMLElement): void => {
  const seconds = Number(list.dataset.liveRefresh);
  if (!Number.isFinite(seconds) || seconds <= 0) return;

  let timer: ReturnType<typeof setTimeout> | undefined;

  onStatus((open) => {
    if (open) {
      clearTimeout(timer);
      timer = undefined;
    } else {
      timer ??= setTimeout(() => location.reload(), seconds * 1000);
    }
  });
};

export const setupLiveList = (list: HTMLElement): void => {
  const topic = list.dataset.liveTopic;
  const entryUrl = list.dataset.liveEntry;
  if (!topic || !entryUrl) return;

  const insert = list.dataset.liveInsert ?? "none";
  const moveUp = list.hasAttribute("data-live-move");
  const changes = new Map<string, Change>();
  const generations = new Map<string, number>();
  let epoch = 0;
  let timer: ReturnType<typeof setTimeout> | undefined;

  const place = (threadId: string, entry: HTMLElement | null, change: Change): void => {
    const existing = document.getElementById(`t${threadId}`);
    const focus = existing ? captureFocus(existing) : null;

    if (!entry) {
      if (existing && focus) focusNeighbour(existing, list);
      existing?.remove();
      return;
    }

    if (existing && !(change.answered && moveUp)) {
      existing.replaceWith(entry);
    } else if (existing) {
      existing.remove();
      if (insert === "top") insertEntry(list, entry, insert);
    } else if (insert !== "none" && (change.newThread || (change.answered && moveUp))) {
      insertEntry(list, entry, insert);
    }

    restoreFocus(focus);
  };

  const fetchEntry = async (threadId: string, change: Change): Promise<void> => {
    const started = (generations.get(threadId) ?? 0) + 1;
    const startedEpoch = epoch;
    generations.set(threadId, started);

    const entry = await fetchThreadEntry(entryUrl, threadId);

    if (entry === undefined || generations.get(threadId) !== started || epoch !== startedEpoch) {
      return;
    }

    const before = headerIds(list);

    place(threadId, entry, change);
    restoreMarks();
    markNew(newIds(before, list));
  };

  const flush = (): void => {
    timer = undefined;
    const batch = [...changes];
    changes.clear();

    for (const [threadId, change] of batch) void fetchEntry(threadId, change);
  };

  const resync = async (): Promise<void> => {
    const started = ++epoch;
    const doc = await getDocument(location.href);
    const fresh = doc?.querySelector(".cf-thread-list");
    if (!fresh || started !== epoch) return;

    const before = headerIds(list);
    const focus = captureFocus(list);
    const current = new Map(threads(list).map((thread) => [thread.id, thread]));
    let previous: Element | null = null;

    for (const entry of threads(fresh)) {
      const node = document.adoptNode(entry);
      current.get(node.id)?.remove();
      current.delete(node.id);

      if (previous) {
        previous.after(node);
      } else {
        list.prepend(node);
      }

      previous = node;
    }

    for (const stale of current.values()) stale.remove();

    const empty = fresh.querySelector(":scope > p.empty");
    list.querySelector(":scope > p.empty")?.remove();
    if (empty) list.append(document.adoptNode(empty));

    restoreFocus(focus);
    restoreMarks();
    if (markNew(newIds(before, list)) > 0) markFavicon();
  };

  const whenVisible = resyncWhenVisible(() => void resync());

  const queue = (threadId: string, change: Change): void => {
    const previous = changes.get(threadId);

    changes.set(threadId, {
      answered: change.answered || (previous?.answered ?? false),
      newThread: change.newThread || (previous?.newThread ?? false),
    });

    timer ??= setTimeout(flush, Math.random() * MAX_JITTER);
  };

  subscribe(topic, (frame: LiveFrame) => {
    switch (frame.type) {
      case "message:new":
        markFavicon();
        whenVisible(() =>
          queue(String(frame.thread_id), { answered: true, newThread: frame.new_thread === true }),
        );
        break;

      case "thread:changed":
      case "thread:read":
        if (document.getElementById(`t${String(frame.thread_id)}`)) {
          whenVisible(() => queue(String(frame.thread_id), { answered: false, newThread: false }));
        }
        break;

      case "message:scored":
        showScore(
          document.getElementById(`m${String(frame.message_id)}`)?.querySelector(".votes"),
          frame as unknown as Score,
        );
        break;

      case "resync":
        whenVisible(() => void resync());
        break;
    }
  });

  setupRefreshFallback(list);
};
