import { activatePosting, POSTING_ACTIVATED, type PostingActivated } from "./nested-navigation";
import { nestedFoldSelector, postingSelector } from "./selectors";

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
    button.textContent = nested.querySelector(`${postingSelector}.folded`)
      ? "alle aufklappen"
      : "alle zuklappen";
  };

  button.addEventListener("click", () => {
    const folded = !nested.querySelector(`${postingSelector}.folded`);
    for (const posting of nested.querySelectorAll(postingSelector)) setFolded(posting, folded);
    label();
  });

  nested.before(button);
  label();
  return label;
};

const hashTarget = (nested: Element): Element | null => {
  let id: string;
  try {
    id = decodeURIComponent(location.hash.slice(1));
  } catch {
    return null;
  }

  const target = id ? document.getElementById(id) : null;
  return target && nested.contains(target) ? target.closest(postingSelector) : null;
};

export const setupNestedFold = (): void => {
  const nested = document.querySelector(nestedFoldSelector);
  if (!nested) return;

  for (const posting of nested.querySelectorAll(postingSelector)) addButton(posting);
  const label = allButton(nested);
  nested.classList.add("enhanced");

  const follow = (): void => {
    const target = hashTarget(nested);
    if (!target) return;

    activatePosting(target);
    target.scrollIntoView();
  };

  nested.addEventListener(POSTING_ACTIVATED, (event) => {
    const { previous } = (event as PostingActivated).detail;
    if (!(event.target instanceof Element)) return;

    if (previous && previous !== event.target) setFolded(previous, true);
    setFolded(event.target, false);
    label();
  });

  window.addEventListener("hashchange", follow);

  if (hashTarget(nested)) follow();
  else nested.querySelector(`${postingSelector}.active`)?.scrollIntoView();

  new MutationObserver((records) => {
    for (const { addedNodes } of records) {
      for (const node of addedNodes) {
        if (!(node instanceof Element)) continue;

        if (node.matches(postingSelector)) {
          addButton(node);
        }

        for (const posting of node.querySelectorAll(postingSelector)) {
          addButton(posting);
        }
      }
    }

    label();
  }).observe(nested, { childList: true, subtree: true });
};
