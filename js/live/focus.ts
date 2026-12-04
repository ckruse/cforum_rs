const focusableSelector = "a[href], button, input, select, textarea, [tabindex]";

interface FocusPosition {
  id: string;
  index: number;
}

export const captureFocus = (container: Element): FocusPosition | null => {
  const active = document.activeElement;
  if (!(active instanceof HTMLElement) || !container.contains(active)) return null;

  const owner = active.id ? active : active.parentElement?.closest<HTMLElement>("[id]");
  if (!owner) return null;

  const focusables = [owner, ...owner.querySelectorAll<HTMLElement>(focusableSelector)];
  return { id: owner.id, index: focusables.indexOf(active) };
};

export const restoreFocus = (position: FocusPosition | null): void => {
  if (!position) return;

  const owner = document.getElementById(position.id);
  if (!owner) return;

  const focusables = [owner, ...owner.querySelectorAll<HTMLElement>(focusableSelector)];
  const target = focusables[position.index];

  if (target && target !== document.activeElement) {
    target.focus({ preventScroll: true });
  }
};

const neighbour = (element: Element, step: "nextElementSibling" | "previousElementSibling") => {
  let sibling = element[step];

  while (sibling && !sibling.matches("article.cf-thread")) {
    sibling = sibling[step];
  }

  return sibling;
};

export const focusNeighbour = (removed: Element, fallback: HTMLElement): void => {
  const sibling =
    neighbour(removed, "nextElementSibling") ?? neighbour(removed, "previousElementSibling");
  const target = sibling?.querySelector<HTMLElement>(focusableSelector);

  if (target) {
    target.focus({ preventScroll: true });
    return;
  }

  fallback.setAttribute("tabindex", "-1");
  fallback.focus({ preventScroll: true });
};
