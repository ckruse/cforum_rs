export type Disclosure = {
  button: HTMLButtonElement;
  isOpen: () => boolean;
  setOpen: (open: boolean) => void;
  isRendered: () => boolean;
};

export const disclosure = (
  container: HTMLElement,
  list: HTMLElement,
  label: string,
  className: string,
): Disclosure => {
  const button = document.createElement("button");
  button.type = "button";
  button.className = className;
  button.textContent = label;
  button.setAttribute("aria-controls", list.id);

  const isOpen = (): boolean => button.getAttribute("aria-expanded") === "true";
  const setOpen = (open: boolean): void => {
    button.setAttribute("aria-expanded", String(open));
    container.toggleAttribute("data-collapsed", !open);
  };
  const isRendered = (): boolean =>
    typeof button.checkVisibility !== "function" || button.checkVisibility();

  setOpen(false);
  button.addEventListener("click", () => setOpen(!isOpen()));
  list.before(button);

  return { button, isOpen, setOpen, isRendered };
};
