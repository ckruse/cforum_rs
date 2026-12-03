import { announce } from "./announce";
import { localThreadsSelector } from "./selectors";

const THREAD = "article.cf-thread";
const HIDDEN_SUFFIX = "_hidden_state";
const OPEN_CLOSE_SUFFIX = "_oc_state";

const storage = (): Storage | undefined => {
  try {
    const store = window.localStorage;
    const probe = "cf_storage_probe";
    store.setItem(probe, probe);
    store.removeItem(probe);
    return store;
  } catch {
    return undefined;
  }
};

const icon = (sprite: string, name: string): SVGSVGElement => {
  const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  svg.setAttribute("aria-hidden", "true");
  svg.setAttribute("viewBox", "0 0 1792 1792");

  const use = document.createElementNS("http://www.w3.org/2000/svg", "use");
  use.setAttribute("href", `${sprite}#${name}`);
  svg.append(use);

  return svg;
};

const iconButton = (
  sprite: string,
  name: string,
  label: string,
  action: string,
  describedBy: string | undefined,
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

  button.append(icon(sprite, name), text);
  return button;
};

const answersOf = (thread: Element): HTMLElement | null =>
  thread.querySelector<HTMLElement>(":scope > ol");

const rootHeader = (thread: Element): HTMLElement | null =>
  thread.querySelector<HTMLElement>(":scope > header.cf-message-header");

const CLOSED_STATUS = "local-closed-status";

const setClosed = (
  sprite: string,
  thread: HTMLElement,
  button: HTMLButtonElement,
  closed: boolean,
): void => {
  thread.classList.toggle("closed", closed);
  button.setAttribute("aria-expanded", String(!closed));
  button
    .querySelector("use")
    ?.setAttribute("href", `${sprite}#svg-folder-${closed ? "closed" : "open"}`);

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

const threadLink = (thread: Element | null): HTMLElement | null =>
  thread?.querySelector<HTMLElement>(":scope > header.cf-message-header .message-link") ?? null;

export const setupLocalThreads = (): void => {
  const list = document.querySelector<HTMLElement>(localThreadsSelector);
  const store = storage();
  if (!list || !store) return;

  const sprite = list.dataset.icons ?? "";
  const hidden = new Set<string>();
  let notice: HTMLElement | undefined;

  const resetHidden = (): void => {
    const keys = Array.from({ length: store.length }, (_, index) => store.key(index));

    for (const key of keys) {
      if (key?.endsWith(HIDDEN_SUFFIX)) store.removeItem(key);
    }

    location.reload();
  };

  const updateNotice = (): void => {
    if (hidden.size === 0) {
      notice?.remove();
      notice = undefined;
      return;
    }

    if (!notice) {
      notice = document.createElement("p");
      notice.className = "cf-hidden-notice";

      const text = document.createElement("span");
      const separator = document.createElement("span");
      separator.setAttribute("aria-hidden", "true");
      separator.textContent = "·";

      const button = document.createElement("button");
      button.type = "button";
      button.className = "cf-btn btn-link";
      button.textContent = "wieder einblenden";
      button.addEventListener("click", resetHidden);

      notice.append(text, separator, button);
      list.before(notice);
    }

    const text = notice.querySelector("span");
    if (text) {
      text.textContent =
        hidden.size === 1 ? "1 Thread ausgeblendet" : `${hidden.size} Threads ausgeblendet`;
    }
  };

  const apply = (thread: HTMLElement): void => {
    if (store.getItem(`${thread.id}${HIDDEN_SUFFIX}`) === "hidden") {
      thread.remove();
      hidden.add(thread.id);
      return;
    }

    const header = rootHeader(thread);
    if (!header || header.querySelector("[data-local-action]")) return;

    const subject = header.querySelector<HTMLElement>(".subject")?.id || undefined;
    const icons = document.createElement("span");
    icons.className = "thread-icons";

    const answers = answersOf(thread);

    if (answers) {
      const toggle = iconButton(sprite, "svg-folder-open", "Antworten anzeigen", "toggle", subject);
      answers.id ||= `${thread.id}-answers`;
      toggle.setAttribute("aria-controls", answers.id);
      setClosed(
        sprite,
        thread,
        toggle,
        store.getItem(`${thread.id}${OPEN_CLOSE_SUFFIX}`) === "closed",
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

  const hideThread = (thread: HTMLElement): void => {
    const threads = [...list.querySelectorAll<HTMLElement>(`:scope > ${THREAD}`)];
    const index = threads.indexOf(thread);
    const neighbour = threads[index + 1] ?? threads[index - 1] ?? null;

    store.setItem(`${thread.id}${HIDDEN_SUFFIX}`, "hidden");
    thread.remove();
    hidden.add(thread.id);
    updateNotice();

    (threadLink(neighbour) ?? notice?.querySelector("button"))?.focus();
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

    if (button.dataset.localAction === "toggle") toggleThread(thread, button);
    else hideThread(thread);
  });

  for (const thread of list.querySelectorAll<HTMLElement>(`:scope > ${THREAD}`)) apply(thread);
  updateNotice();

  new MutationObserver((records) => {
    for (const { addedNodes } of records) {
      for (const node of addedNodes) {
        if (node instanceof HTMLElement && node.matches(THREAD) && node.isConnected) apply(node);
      }
    }

    updateNotice();
  }).observe(list, { childList: true });
};
