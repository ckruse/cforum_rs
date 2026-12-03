import { showNotice } from "../alerts";
import { watchedThreads } from "./store";

const MAX_TOPICS = 19;

const shownOnPage = (threadId: string): boolean =>
  document.getElementById(`t${threadId}`) !== null ||
  document.querySelector(`#thread-tree[data-live-topic="thread:${threadId}"]`) !== null;

export const setupWatchLive = async (store: Storage): Promise<void> => {
  if (typeof WebSocket === "undefined") return;

  const watched = [...watchedThreads(store)]
    .toSorted(([, a], [, b]) => b.added - a.added)
    .slice(0, MAX_TOPICS);
  if (watched.length === 0) return;

  const [{ subscribe }, { markFavicon }] = await Promise.all([
    import("../live/connection"),
    import("../live/favicon"),
  ]);

  for (const [threadId, { subject, url }] of watched) {
    subscribe(`thread:${threadId}`, (frame) => {
      if (frame.type !== "message:new" || shownOnPage(threadId)) return;

      markFavicon();
      showNotice(`Neue Antwort im gemerkten Thread „${subject}“`, url);
    });
  }
};
