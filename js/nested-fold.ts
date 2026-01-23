import { nestedFoldSelector } from "./selectors";

const POSTING = "article.cf-thread-message";
const UNFOLD_BUTTON = ":scope > .posting-header > .cf-message-header-unfold-button";

const setFolded = (posting: Element, folded: boolean): void => {
  posting.classList.toggle("folded", folded);

  const button = posting.querySelector(UNFOLD_BUTTON);
  if (!button) return;

  button.textContent = folded ? "aufklappen" : "zuklappen";
  button.setAttribute("aria-expanded", String(!folded));
};

const addButton = (posting: Element): void => {
  const header = posting.querySelector(":scope > .posting-header");
  if (!header || posting.querySelector(UNFOLD_BUTTON)) return;

  const button = document.createElement("button");
  button.type = "button";
  button.className = "cf-message-header-unfold-button";
  button.setAttribute("aria-describedby", `${posting.id}-title`);
  button.addEventListener("click", () => setFolded(posting, !posting.classList.contains("folded")));
  header.append(button);

  setFolded(posting, posting.classList.contains("folded"));
};

const allButton = (nested: Element): (() => void) => {
  const button = document.createElement("button");
  button.type = "button";
  button.className = "cf-btn cf-fold-all";

  const label = (): void => {
    button.textContent = nested.querySelector(`${POSTING}.folded`)
      ? "alle aufklappen"
      : "alle zuklappen";
  };

  button.addEventListener("click", () => {
    const folded = !nested.querySelector(`${POSTING}.folded`);
    for (const posting of nested.querySelectorAll(POSTING)) setFolded(posting, folded);
    label();
  });

  nested.before(button);
  label();
  return label;
};

const activate = (nested: Element, posting: Element): void => {
  const active = nested.querySelector(`${POSTING}.active`);

  if (active && active !== posting) {
    active.classList.remove("active");
    active.querySelector(".permalink[aria-current]")?.removeAttribute("aria-current");
    setFolded(active, true);
  }

  posting.classList.add("active");
  posting.querySelector(".permalink")?.setAttribute("aria-current", "true");
  setFolded(posting, false);
  posting.scrollIntoView();
};

const hashTarget = (nested: Element): Element | null => {
  const id = decodeURIComponent(location.hash.slice(1));
  const target = id ? document.getElementById(id) : null;
  return target && nested.contains(target) ? target.closest(POSTING) : null;
};

export const setupNestedFold = (): void => {
  const nested = document.querySelector(nestedFoldSelector);
  if (!nested) return;

  for (const posting of nested.querySelectorAll(POSTING)) addButton(posting);
  const label = allButton(nested);

  const follow = (): void => {
    const target = hashTarget(nested);
    if (!target) return;

    activate(nested, target);
    label();
  };

  window.addEventListener("hashchange", follow);

  if (hashTarget(nested)) follow();
  else nested.querySelector(`${POSTING}.active`)?.scrollIntoView();

  new MutationObserver((records) => {
    for (const { addedNodes } of records) {
      for (const node of addedNodes) {
        if (!(node instanceof Element)) continue;

        if (node.matches(POSTING)) {
          addButton(node);
        }

        for (const posting of node.querySelectorAll(POSTING)) {
          addButton(posting);
        }
      }
    }

    label();
  }).observe(nested, { childList: true, subtree: true });
};
