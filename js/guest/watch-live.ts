import { showNotice } from "../alerts";
import { sorted } from "../utils";
import { readPrefs, watchedThreads } from "./store";

const MAX_TOPICS = 19;

const shownOnPage = (threadId: string): boolean =>
  document.getElementById(`t${threadId}`) !== null ||
  document.querySelector(`#thread-tree[data-live-topic="thread:${threadId}"]`) !== null;

const messageUrl = (url: string, messageId: unknown): string =>
  typeof messageId === "number" ? `${url}#m${messageId}` : url;

export const setupWatchLive = async (store: Storage): Promise<void> => {
  if (typeof WebSocket === "undefined") return;

  const watched = sorted([...watchedThreads(store)], ([, a], [, b]) => b.added - a.added).slice(
    0,
    MAX_TOPICS,
  );
  if (watched.length === 0) return;

  const { systemNotify } = readPrefs(store);

  const [{ subscribe }, { markFavicon }, system] = await Promise.all([
    import("../live/connection"),
    import("../live/favicon"),
    systemNotify ? import("../live/system-notification") : undefined,
  ]);

  for (const [threadId, { subject, url }] of watched) {
    subscribe(`thread:${threadId}`, (frame) => {
      if (frame.type !== "message:new") return;

      const message = `Neue Antwort im gemerkten Thread „${subject}“`;

      system
        ?.showSystemNotification(message, messageUrl(url, frame.message_id), url)
        .catch(() => undefined);

      if (shownOnPage(threadId)) return;

      markFavicon();
      showNotice(message, url);
    });
  }
};
