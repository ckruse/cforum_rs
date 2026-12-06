import { enhancePostingDisclosures } from "./posting-disclosures";
import { focusableSelector } from "./selectors";

const CLIENT_CLASSES = ["folded", "active", "new"] as const;

const serverHtml = new WeakMap<Element, string>();

interface FocusedControl {
  key: string | null;
  index: number;
}

const controlKey = (element: Element): string | null => {
  const controls = element.getAttribute("aria-controls");
  if (controls) return `controls:${controls}`;

  if (element instanceof HTMLAnchorElement) return `href:${element.getAttribute("href") ?? ""}`;

  const form = element.closest("form");
  if (form) return `form:${form.getAttribute("action") ?? ""}`;

  return null;
};

const focusables = (root: Element): HTMLElement[] => [
  ...root.querySelectorAll<HTMLElement>(focusableSelector),
];

const focusedControl = (root: Element): FocusedControl | null => {
  const active = document.activeElement;
  if (!(active instanceof HTMLElement) || !root.contains(active)) return null;

  return { key: controlKey(active), index: focusables(root).indexOf(active) };
};

const openPanels = (root: Element): Set<string> =>
  new Set(
    [...root.querySelectorAll('[aria-controls][aria-expanded="true"]')].flatMap(
      (button) => button.getAttribute("aria-controls") ?? [],
    ),
  );

const restoreControl = (root: Element, control: FocusedControl): void => {
  const candidates = focusables(root);
  let target: HTMLElement | undefined;

  if (control.key) {
    target = candidates.find((candidate) => controlKey(candidate) === control.key);
  }

  target ??= candidates[control.index] ?? candidates[0];
  target?.focus({ preventScroll: true });
};

const replaceChild = (article: Element, fresh: Element, selector: string): void => {
  const current = article.querySelector(selector);
  const next = fresh.querySelector(selector);
  if (!current || !next) return;

  const html = next.outerHTML;
  if (serverHtml.get(current) === html) return;

  const open = openPanels(current);
  const focused = focusedControl(current);
  const node = document.adoptNode(next);

  current.replaceWith(node);
  serverHtml.set(node, html);
  enhancePostingDisclosures(node, open);

  if (focused) restoreControl(node, focused);
};

const syncModerationText = (article: Element, fresh: Element): void => {
  const current = article.querySelector(":scope > .cf-moderation-text");
  const next = fresh.querySelector(":scope > .cf-moderation-text");

  if (!next) {
    current?.remove();
  } else if (current) {
    current.replaceWith(document.adoptNode(next));
  } else {
    article.querySelector(":scope > .posting-header")?.after(document.adoptNode(next));
  }
};

const syncDeleted = (article: Element, fresh: Element): void => {
  const deleted =
    fresh.querySelector(":scope > .cf-posting-content")?.classList.contains("deleted") ?? false;
  article.querySelector(":scope > .cf-posting-content")?.classList.toggle("deleted", deleted);
};

export const syncPostings = (doc: Document): void => {
  for (const article of document.querySelectorAll<HTMLElement>("article.cf-thread-message[id]")) {
    const fresh = doc.getElementById(article.id);
    if (!fresh?.matches("article.cf-thread-message")) continue;

    const kept = CLIENT_CLASSES.filter((name) => article.classList.contains(name));
    article.className = fresh.className;
    for (const name of CLIENT_CLASSES) article.classList.toggle(name, kept.includes(name));

    replaceChild(article, fresh, ":scope > .posting-header .details");
    syncModerationText(article, fresh);
    syncDeleted(article, fresh);
    replaceChild(article, fresh, ":scope > .posting-footer");
  }
};

export const syncTree = (doc: Document): void => {
  const tree = document.getElementById("thread-tree");
  const fresh = doc.getElementById("thread-tree");
  if (!tree || !fresh) return;

  tree.replaceWith(document.adoptNode(fresh));
  document.dispatchEvent(new CustomEvent("cf:thread-replaced"));
};
