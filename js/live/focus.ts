const focusableSelector = "a[href], button, input, select, textarea, [tabindex]";

export interface FocusPosition {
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
