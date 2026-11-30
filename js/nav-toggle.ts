import { dropdownMenuSelector, navCollapsibleSelector } from "./selectors";

type Disclosure = {
  button: HTMLButtonElement;
  isOpen: () => boolean;
  setOpen: (open: boolean) => void;
  isRendered: () => boolean;
};

const disclosure = (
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

const closeOnEscape = (target: HTMLElement, menu: Disclosure): void => {
  target.addEventListener("keydown", (event) => {
    if (event.key !== "Escape" || !menu.isOpen() || !menu.isRendered()) return;
    event.stopPropagation();
    menu.setOpen(false);
    menu.button.focus();
  });
};

const enhanceNav = (nav: HTMLElement): void => {
  const list = nav.querySelector<HTMLElement>(":scope > ul[id]");
  if (!list) return;

  const menu = disclosure(nav, list, "Menü", "cf-nav-toggle");
  closeOnEscape(list, menu);
};

const enhanceDropdown = (item: HTMLElement): void => {
  const list = item.querySelector<HTMLElement>(":scope > ul[id]");
  const label = item.dataset.dropdownLabel;
  if (!list || !label) return;

  const menu = disclosure(item, list, label, "cf-nav-dropdown-toggle");
  item.setAttribute("data-dropdown", "");
  closeOnEscape(item, menu);

  item.addEventListener("focusout", (event) => {
    const next = event.relatedTarget;
    if (next instanceof Node && !item.contains(next)) menu.setOpen(false);
  });

  document.addEventListener("click", (event) => {
    if (event.target instanceof Node && !item.contains(event.target)) menu.setOpen(false);
  });
};

export const setupNavToggle = (): void => {
  document.querySelectorAll<HTMLElement>(dropdownMenuSelector).forEach(enhanceDropdown);
  document.querySelectorAll<HTMLElement>(navCollapsibleSelector).forEach(enhanceNav);
};
