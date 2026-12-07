import { announce } from "./announce";
import { createdAtOf, type ReadState } from "./guest/read";
import { setWatched, watchedThreads, type Prefs, type Visit } from "./guest/store";
import { suppressPreview } from "./utils";
import { markNew } from "./live/markers";

const THREAD = "article.cf-thread";
const HEADER = ".cf-message-header[id]";
const HIDDEN_SUFFIX = "_hidden_state";
const OPEN_CLOSE_SUFFIX = "_oc_state";
const SHOW_READ_KEY = "cf_guest_show_read";
const CLOSED_STATUS = "local-closed-status";

interface LocalThreadsOptions {
  store: Storage;
  read: ReadState;
  visit: Visit;
  prefs: Prefs;
}

interface Notice {
  line: HTMLElement;
  label: HTMLElement;
}

const useIcon = (sprite: string, name: string, className: string): SVGUseElement => {
  const use = document.createElementNS("http://www.w3.org/2000/svg", "use");
  use.setAttribute("class", className);
  use.setAttribute("href", `${sprite}#${name}`);
  return use;
};

const icon = (sprite: string, name: string, preview?: string): SVGSVGElement => {
  const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  svg.setAttribute("aria-hidden", "true");
  svg.setAttribute("viewBox", "0 0 1792 1792");
  svg.append(useIcon(sprite, name, "state"));
  if (preview) svg.append(useIcon(sprite, preview, "preview"));

  return svg;
};

const iconButton = (
  sprite: string,
  name: string,
  label: string,
  action: string,
  describedBy: string | undefined,
  preview?: string,
): HTMLButtonElement => {
  const button = document.createElement("button");
  button.type = "button";
  button.className = "icon-button";
  button.dataset.localAction = action;
  button.title = label;
  if (describedBy) button.setAttribute("aria-describedby", describedBy);

  const text = document.createElement("span");
  text.className = "visually-hidden";
  text.textContent = label;

  button.append(icon(sprite, name, preview), text);
  return button;
};

const setToggleIcons = (
  sprite: string,
  button: HTMLButtonElement,
  state: string,
  preview: string,
  title: string,
): void => {
  button.querySelector("use.state")?.setAttribute("href", `${sprite}#${state}`);
  button.querySelector("use.preview")?.setAttribute("href", `${sprite}#${preview}`);
  button.title = title;
};

const answersOf = (thread: Element): HTMLElement | null =>
  thread.querySelector<HTMLElement>(":scope > ol");

const rootHeader = (thread: Element): HTMLElement | null =>
  thread.querySelector<HTMLElement>(":scope > header.cf-message-header");

const threadLink = (thread: Element | null): HTMLElement | null =>
  thread?.querySelector<HTMLElement>(":scope > header.cf-message-header .message-link") ?? null;

const setClosed = (
  sprite: string,
  thread: HTMLElement,
  button: HTMLButtonElement,
  closed: boolean,
): void => {
  thread.classList.toggle("closed", closed);
  button.setAttribute("aria-expanded", String(!closed));
  setToggleIcons(
    sprite,
    button,
    `svg-folder-${closed ? "closed" : "open"}`,
    `svg-folder-${closed ? "open" : "closed"}`,
    closed ? "Thread öffnen" : "Thread schließen",
  );

  const link = rootHeader(thread)?.querySelector(".message-link");
  const status = link?.querySelector(`.${CLOSED_STATUS}`);

  if (!closed) {
    status?.remove();
  } else if (link && !status) {
    const text = document.createElement("span");
    text.className = `visually-hidden ${CLOSED_STATUS}`;
    text.textContent = " (Thread zugeklappt, Antworten ausgeblendet)";
    link.append(text);
  }
};

const setWatchButton = (sprite: string, button: HTMLButtonElement, watched: boolean): void => {
  button.setAttribute("aria-pressed", String(watched));
  button.classList.toggle("is-set", watched);
  setToggleIcons(
    sprite,
    button,
    `svg-${watched ? "subscribe" : "unsubscribe"}`,
    `svg-${watched ? "unsubscribe" : "subscribe"}`,
    watched ? "Nicht mehr merken" : "Thread merken",
  );
};

const showUnread = (header: HTMLElement, unread: number): void => {
  const infos = header.querySelector(":scope > .num-infos");
  infos?.querySelector(":scope > .num-unread")?.remove();
  if (!infos || unread === 0) return;

  const count = document.createElement("span");
  count.className = "num-unread";
  count.textContent = String(unread);

  const label = document.createElement("span");
  label.className = "visually-hidden";
  label.textContent = " ungelesen";

  count.append(label);
  infos.append(count);
};

const takeShowRead = (): boolean => {
  try {
    const show = sessionStorage.getItem(SHOW_READ_KEY) === "yes";
    sessionStorage.removeItem(SHOW_READ_KEY);
    return show;
  } catch {
    return false;
  }
};

const revealRead = (): void => {
  try {
    sessionStorage.setItem(SHOW_READ_KEY, "yes");
  } catch {
    return;
  }

  location.reload();
};

const noticeLine = (action: string, onClick: () => void): Notice => {
  const line = document.createElement("p");
  line.className = "cf-hidden-notice";

  const label = document.createElement("span");

  const separator = document.createElement("span");
  separator.setAttribute("aria-hidden", "true");
  separator.textContent = "·";

  const button = document.createElement("button");
  button.type = "button";
  button.className = "cf-btn btn-link";
  button.textContent = action;
  button.addEventListener("click", onClick);

  line.append(label, separator, button);
  return { line, label };
};

const threadsText = (count: number, one: string, many: string): string =>
  count === 1 ? `1 ${one}Thread ausgeblendet` : `${count} ${many}Threads ausgeblendet`;

export const setupLocalThreads = (
  list: HTMLElement,
  { store, read, visit, prefs }: LocalThreadsOptions,
): void => {
  const sprite = list.dataset.icons ?? "";
  const showRead = takeShowRead();
  const hidden = new Set<string>();
  const hiddenRead = new Set<string>();
  const notices = new Map<string, Notice>();

  const resetHidden = (): void => {
    const keys = Array.from({ length: store.length }, (_, index) => store.key(index));

    for (const key of keys) {
      if (key?.endsWith(HIDDEN_SUFFIX)) store.removeItem(key);
    }

    location.reload();
  };

  const updateNotice = (
    kind: string,
    count: number,
    text: string,
    action: string,
    onClick: () => void,
  ): void => {
    let notice = notices.get(kind);

    if (count === 0) {
      notice?.line.remove();
      notices.delete(kind);
      return;
    }

    if (!notice) {
      notice = noticeLine(action, onClick);
      notices.set(kind, notice);
      list.before(notice.line);
    }

    notice.label.textContent = text;
  };

  const updateNotices = (): void => {
    updateNotice(
      "hidden",
      hidden.size,
      threadsText(hidden.size, "", ""),
      "wieder einblenden",
      resetHidden,
    );
    updateNotice(
      "read",
      hiddenRead.size,
      threadsText(hiddenRead.size, "gelesener ", "gelesene "),
      "anzeigen",
      revealRead,
    );
  };

  const apply = (thread: HTMLElement): void => {
    if (store.getItem(`${thread.id}${HIDDEN_SUFFIX}`) === "hidden") {
      thread.remove();
      hidden.add(thread.id);
      return;
    }

    read.decorate(thread);

    const watched = watchedThreads(store).has(thread.id.slice(1));
    const headers = [...thread.querySelectorAll<HTMLElement>(HEADER)];
    const allRead = headers.every(read.isRead);

    if (prefs.hideRead && !showRead && allRead && !watched) {
      thread.remove();
      hiddenRead.add(thread.id);
      return;
    }

    const header = rootHeader(thread);
    if (!header) return;

    showUnread(header, headers.filter((h) => !read.isKnown(h)).length);

    if (prefs.markNew) {
      const fresh = headers.filter(
        (h) => (createdAtOf(h) ?? 0) > visit.previous && !read.isRead(h),
      );
      markNew(
        fresh.map((h) => h.id),
        true,
      );
    }

    if (header.querySelector("[data-local-action]")) return;

    const subject = header.querySelector<HTMLElement>(".subject")?.id || undefined;
    const icons = document.createElement("span");
    icons.className = "thread-icons";

    const watch = iconButton(
      sprite,
      "svg-unsubscribe",
      "Thread merken",
      "watch",
      subject,
      "svg-subscribe",
    );
    setWatchButton(sprite, watch, watched);
    icons.append(watch);

    const answers = answersOf(thread);

    if (answers) {
      const toggle = iconButton(
        sprite,
        "svg-folder-open",
        "Antworten anzeigen",
        "toggle",
        subject,
        "svg-folder-closed",
      );
      const state = store.getItem(`${thread.id}${OPEN_CLOSE_SUFFIX}`);
      answers.id ||= `${thread.id}-answers`;
      toggle.setAttribute("aria-controls", answers.id);
      setClosed(
        sprite,
        thread,
        toggle,
        state === "closed" || (!state && prefs.closeRead && allRead),
      );
      icons.append(toggle);
    }

    icons.append(iconButton(sprite, "svg-remove", "Thread ausblenden", "hide", subject));
    header.append(icons);
  };

  const toggleThread = (thread: HTMLElement, button: HTMLButtonElement): void => {
    const closed = !thread.classList.contains("closed");
    store.setItem(`${thread.id}${OPEN_CLOSE_SUFFIX}`, closed ? "closed" : "open");
    setClosed(sprite, thread, button, closed);
  };

  const toggleWatch = (thread: HTMLElement, button: HTMLButtonElement): void => {
    const watched = button.getAttribute("aria-pressed") !== "true";

    setWatched(
      store,
      thread.id.slice(1),
      watched
        ? {
            url: threadLink(thread)?.getAttribute("href") ?? "",
            subject: rootHeader(thread)?.querySelector(".subject")?.textContent.trim() ?? "",
            added: Date.now(),
          }
        : null,
    );
    setWatchButton(sprite, button, watched);

    announce(watched ? "Thread gemerkt" : "Thread nicht mehr gemerkt");
    document.dispatchEvent(new CustomEvent("cf:watch-changed"));
  };

  const hideThread = (thread: HTMLElement): void => {
    const threads = [...list.querySelectorAll<HTMLElement>(`:scope > ${THREAD}`)];
    const index = threads.indexOf(thread);
    const neighbour = threads[index + 1] ?? threads[index - 1] ?? null;

    store.setItem(`${thread.id}${HIDDEN_SUFFIX}`, "hidden");
    thread.remove();
    hidden.add(thread.id);
    updateNotices();

    (threadLink(neighbour) ?? notices.get("hidden")?.line.querySelector("button"))?.focus();
    announce("Thread ausgeblendet");
  };

  list.addEventListener("click", (event) => {
    const button =
      event.target instanceof Element
        ? event.target.closest<HTMLButtonElement>("button[data-local-action]")
        : null;
    const thread = button?.closest<HTMLElement>(THREAD);
    if (!button || !thread) return;

    event.preventDefault();

    switch (button.dataset.localAction) {
      case "toggle":
        toggleThread(thread, button);
        suppressPreview(button);
        break;
      case "watch":
        toggleWatch(thread, button);
        suppressPreview(button);
        break;
      default:
        hideThread(thread);
    }
  });

  for (const thread of list.querySelectorAll<HTMLElement>(`:scope > ${THREAD}`)) apply(thread);
  updateNotices();

  new MutationObserver((records) => {
    for (const { addedNodes } of records) {
      for (const node of addedNodes) {
        if (node instanceof HTMLElement && node.matches(THREAD) && node.isConnected) apply(node);
      }
    }

    updateNotices();
  }).observe(list, { childList: true });
};
