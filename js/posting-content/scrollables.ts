import { scrollableSelector } from "../selectors";

const attributes = ["tabindex", "role", "aria-label"];

export const updateScrollable = (element: HTMLElement): void => {
  const scrolls = element.scrollWidth > element.clientWidth;

  for (const name of attributes) {
    const stored = `data-scrollable-${name}`;
    const current = element.getAttribute(name);

    if (current !== null && !element.hasAttribute(stored)) {
      element.setAttribute(stored, current);
    }

    const value = element.getAttribute(stored);
    if (value === null) {
      continue;
    }

    if (scrolls) {
      element.setAttribute(name, value);
    } else {
      element.removeAttribute(name);
    }
  }
};

export const watchScrollables = (root: ParentNode = document): void => {
  const updateAll = (): void => {
    for (const element of root.querySelectorAll<HTMLElement>(scrollableSelector)) {
      updateScrollable(element);
    }
  };

  updateAll();

  const observer = new ResizeObserver(updateAll);
  for (const content of root.querySelectorAll(".cf-posting-content")) {
    observer.observe(content);
  }
};
