import { setupUserLive } from "./user";

export const setupLive = async (): Promise<void> => {
  const userId = document.body.dataset.userId;
  if (userId) setupUserLive(userId);

  const list = document.querySelector<HTMLElement>(
    ".cf-thread-list[data-live-topic]:not(#thread-tree)",
  );
  if (list) {
    const { setupLiveList } = await import("./thread-list");
    setupLiveList(list);
  }

  const tree = document.querySelector<HTMLElement>("#thread-tree[data-live-topic]");
  if (tree) {
    const { setupLiveThread } = await import("./thread-page");
    setupLiveThread(tree);
  }
};
