import { localThreadsSelector } from "../selectors";
import { setupDisplayMenu } from "./display-menu";
import { createReadState, setupReadTracking } from "./read";
import { storage } from "../utils";
import { readPrefs, touchVisit } from "./store";

export const setupGuest = (): void => {
  const store = storage();
  if (!store) return;

  const visit = touchVisit(store);
  const prefs = readPrefs(store);
  const read = createReadState(store, visit);

  setupReadTracking(read);
  setupDisplayMenu(store);

  const list = document.querySelector<HTMLElement>(localThreadsSelector);

  if (list) {
    void import("../local-threads").then(({ setupLocalThreads }) => {
      setupLocalThreads(list, { store, read, visit, prefs });

      if (list.hasAttribute("data-watchlist")) {
        void import("./watchlist").then(({ setupWatchlist }) => setupWatchlist(list, store));
      }
    });
  }

  if (prefs.foldQuotes && document.querySelector(".cf-posting-content blockquote")) {
    void import("../fold-quotes").then(({ setupFoldQuotes }) => setupFoldQuotes());
  }

  void import("./watch-live").then(({ setupWatchLive }) => setupWatchLive(store));
};
