import { showNotice } from "../alerts";
import { onStatus, subscribe, type LiveFrame } from "./connection";
import { markFavicon } from "./favicon";
import { notifySystem, updateAppBadge } from "./system-notification";

interface Counts {
  notifications: number;
  mails: number;
  score: string;
  title: string;
}

const showCount = (countId: string, itemId: string, count: number): void => {
  const display = document.getElementById(countId);

  if (display) {
    const hint = document.createElement("span");
    hint.className = "visually-hidden";
    hint.textContent = " ungelesen";
    display.replaceChildren(`(${count.toLocaleString("de-DE")}`, hint, ")");
  }

  document.getElementById(itemId)?.classList.toggle("new", count > 0);
};

const baseTitle = (): string => {
  const prefix = document.body.dataset.titleInfos ?? "";
  return prefix && document.title.startsWith(prefix)
    ? document.title.slice(prefix.length)
    : document.title;
};

export const applyCounts = (counts: Counts): void => {
  showCount("notifications-display", "user-notifications", counts.notifications);
  showCount("mails", "post-link", counts.mails);

  const score = document.getElementById("user-score");
  if (score) score.textContent = counts.score;

  document.title = `${counts.title}${baseTitle()}`;
  document.body.dataset.titleInfos = counts.title;
  updateAppBadge(counts.notifications + counts.mails);
};

const announceNew = (message: string, path: string): void => {
  showNotice(message, path);
  markFavicon();
  notifySystem(message, path).catch(() => undefined);
};

export const setupUserLive = (userId: string): void => {
  subscribe(`user:${userId}`, (frame: LiveFrame) => {
    switch (frame.type) {
      case "counts":
        applyCounts(frame as unknown as Counts);
        break;

      case "notification:new":
        announceNew(String(frame.subject), String(frame.path));
        break;

      case "mail:new":
        announceNew(
          `Neue private Nachricht von ${String(frame.sender)}: „${String(frame.subject)}“`,
          String(frame.path),
        );
        break;
    }
  });

  onStatus((open) => document.getElementById("user-info")?.classList.toggle("connected", open));
};
