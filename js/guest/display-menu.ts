import { announce } from "../announce";
import { notificationsSupported } from "../live/system-notification";
import { enhanceDropdown } from "../nav-toggle";
import { readPrefs, savePrefs, watchedThreads, type Prefs } from "./store";

const READMODE_COOKIE = "cf_readmode";
const ORDER_COOKIE = "cf_order";

const READMODES: [string, string][] = [
  ["", "Standard"],
  ["thread", "Thread-Ansicht"],
  ["nested", "Nested-Ansicht"],
];

const ORDERS: [string, string][] = [
  ["", "Standard"],
  ["newest-first", "neueste zuerst"],
  ["descending", "absteigend"],
  ["ascending", "aufsteigend"],
];

type FlagPref = Exclude<keyof Prefs, "systemNotify">;

const PREFS: [FlagPref, string][] = [
  ["markNew", "neue Beiträge markieren"],
  ["closeRead", "gelesene Threads zuklappen"],
  ["hideRead", "gelesene Threads ausblenden"],
  ["foldQuotes", "lange Zitate einklappen"],
];

export const cookieValue = (name: string): string => {
  for (const part of document.cookie.split(";")) {
    const [key, ...value] = part.trim().split("=");
    if (key === name) return decodeURIComponent(value.join("="));
  }

  return "";
};

const element = <K extends keyof HTMLElementTagNameMap>(
  tag: K,
  props: Partial<HTMLElementTagNameMap[K]> = {},
  ...children: (Node | string)[]
): HTMLElementTagNameMap[K] => {
  const node = Object.assign(document.createElement(tag), props);
  node.append(...children);
  return node;
};

const choice = (
  type: "radio" | "checkbox",
  name: string,
  value: string,
  label: string,
  checked: boolean,
): HTMLLabelElement =>
  element("label", {}, element("input", { type, name, value, checked }), ` ${label}`);

const radios = (
  legend: string,
  name: string,
  options: [string, string][],
  current: string,
): HTMLFieldSetElement =>
  element(
    "fieldset",
    {},
    element("legend", {}, legend),
    ...options.map(([value, label]) => choice("radio", name, value, label, value === current)),
  );

const NOTIFY_HINT_ID = "display-menu-notify-hint";
const NOTIFY_LABEL = "Systemmitteilung bei Antworten in gemerkten Threads";
const NOTIFY_HINT = "Nur solange das Forum in einem Tab geöffnet ist.";
const NOTIFY_BLOCKED =
  "Systemmitteilungen sind in den Browser-Einstellungen für das Forum blockiert.";
const NOTIFY_DISMISSED = "Systemmitteilungen wurden nicht erlaubt.";

const notifyChoice = (enabled: boolean): Node[] => {
  if (!notificationsSupported()) return [];

  const blocked = Notification.permission === "denied";
  const label = choice("checkbox", "systemNotify", "yes", NOTIFY_LABEL, enabled && !blocked);
  const box = label.querySelector("input") as HTMLInputElement;
  const hint = element(
    "p",
    { className: "hint", id: NOTIFY_HINT_ID },
    blocked ? NOTIFY_BLOCKED : NOTIFY_HINT,
  );

  box.setAttribute("aria-describedby", NOTIFY_HINT_ID);

  box.addEventListener("change", async () => {
    if (!box.checked) return;

    const permission =
      Notification.permission === "default"
        ? await Notification.requestPermission()
        : Notification.permission;

    if (permission === "granted") return;

    box.checked = false;

    if (permission === "denied") hint.textContent = NOTIFY_BLOCKED;
    announce(permission === "denied" ? NOTIFY_BLOCKED : NOTIFY_DISMISSED);
  });

  return [label, hint];
};

const watchedLabel = (store: Storage): string => {
  const count = watchedThreads(store).size;
  return count > 0 ? `Gemerkte Threads (${count})` : "Gemerkte Threads";
};

export const setupDisplayMenu = (store: Storage): void => {
  const nav = document.querySelector<HTMLElement>("#main-nav-more[data-view-options]");
  const action = nav?.dataset.viewOptions;
  const watchedUrl = nav?.dataset.watched;
  if (!nav || !action || !watchedUrl) return;

  const prefs = readPrefs(store);
  const readmode = cookieValue(READMODE_COOKIE);
  const order = cookieValue(ORDER_COOKIE);

  const returnTo = element("input", { type: "hidden", name: "return_to", value: location.href });

  const form = element(
    "form",
    { method: "post", action, className: "cf-display-menu" },
    returnTo,
    radios("Ansicht", "readmode", READMODES, readmode),
    radios("Sortierung", "order", ORDERS, order),
    element(
      "fieldset",
      {},
      element("legend", {}, "In diesem Browser"),
      ...PREFS.map(([key, label]) => choice("checkbox", key, "yes", label, prefs[key])),
      ...notifyChoice(prefs.systemNotify),
    ),
    element("button", { type: "submit", className: "cf-btn" }, "Speichern"),
  );

  form.addEventListener("submit", (event) => {
    const data = new FormData(form);
    const flag = (key: keyof Prefs): boolean => data.get(key) === "yes";
    savePrefs(store, {
      markNew: flag("markNew"),
      closeRead: flag("closeRead"),
      hideRead: flag("hideRead"),
      foldQuotes: flag("foldQuotes"),
      systemNotify: flag("systemNotify"),
    });

    if (data.get("readmode") === readmode && data.get("order") === order) {
      event.preventDefault();
      location.reload();
    }
  });

  const watched = element("a", { href: watchedUrl }, watchedLabel(store));
  document.addEventListener("cf:watch-changed", () => {
    watched.textContent = watchedLabel(store);
  });

  const item = element(
    "li",
    { className: "cf-nav-dropdown" },
    element(
      "ul",
      { className: "cf-nav-dropdown-list", id: "display-menu" },
      element("li", {}, form),
      element("li", {}, watched),
    ),
  );
  item.dataset.dropdownLabel = "Anzeige";

  item.querySelector("ul")?.setAttribute("aria-label", "Anzeige");

  const anchor = nav.querySelector(":scope > li.cites");
  if (anchor) anchor.before(item);
  else nav.append(item);

  enhanceDropdown(item);
};
