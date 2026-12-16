import { announce } from "./announce";

export interface Option<T> {
  label: string;
  image?: string | null;
  hint?: string;
  hintLang?: string;
  value: T;
}

let lists = 0;

const suggestionsText = (count: number): string =>
  count === 1
    ? "1 Vorschlag, mit Pfeiltasten wählen"
    : `${count} Vorschläge, mit Pfeiltasten wählen`;

export class Combobox<T> {
  readonly list: HTMLUListElement;
  private options: Option<T>[] = [];
  private active = -1;

  constructor(
    private readonly field: HTMLInputElement | HTMLTextAreaElement,
    label: string,
    private readonly onPick: (option: Option<T>) => void,
  ) {
    lists += 1;

    this.list = document.createElement("ul");
    this.list.id = `cf-suggestions-${lists}`;
    this.list.className = "cf-suggestions";
    this.list.setAttribute("role", "listbox");
    this.list.setAttribute("aria-label", label);
    this.list.hidden = true;

    if (field instanceof HTMLInputElement) {
      field.setAttribute("role", "combobox");
    }

    field.setAttribute("aria-autocomplete", "list");
    field.setAttribute("aria-controls", this.list.id);
    field.setAttribute("aria-expanded", "false");

    field.addEventListener("keydown", (event) => this.keydown(event as KeyboardEvent));
    field.addEventListener("blur", () => this.hide());

    this.list.addEventListener("mousedown", (event) => event.preventDefault());
    this.list.addEventListener("click", (event) => {
      const item = (event.target as Element).closest<HTMLLIElement>("[role=option]");
      const option = item ? this.options[Number(item.dataset.index)] : undefined;

      if (option) {
        this.pick(option);
      }
    });
  }

  get open(): boolean {
    return !this.list.hidden;
  }

  get current(): Option<T> | undefined {
    return this.options[this.active];
  }

  show(options: Option<T>[], position?: { top: number; left: number }, announceCount = true): void {
    if (options.length === 0) {
      this.hide();
      return;
    }

    const changed = !this.open || options.length !== this.options.length;

    this.options = options;
    this.active = -1;
    this.list.replaceChildren(...options.map((option, index) => this.item(option, index)));
    this.list.classList.toggle("at-caret", position !== undefined);

    if (position) {
      this.list.style.top = `${position.top}px`;
      this.list.style.left = `${position.left}px`;
    } else {
      this.list.style.removeProperty("top");
      this.list.style.removeProperty("left");
    }

    this.list.hidden = false;
    this.field.setAttribute("aria-expanded", "true");
    this.field.removeAttribute("aria-activedescendant");

    if (changed && announceCount) {
      announce(suggestionsText(options.length));
    }
  }

  hide(): void {
    if (!this.open) {
      return;
    }

    this.list.hidden = true;
    this.options = [];
    this.active = -1;
    this.field.setAttribute("aria-expanded", "false");
    this.field.removeAttribute("aria-activedescendant");
  }

  private item(option: Option<T>, index: number): HTMLLIElement {
    const item = document.createElement("li");
    item.id = `${this.list.id}-${index}`;
    item.setAttribute("role", "option");
    item.setAttribute("aria-selected", "false");
    item.dataset.index = String(index);
    item.textContent = option.label;

    if (option.image) {
      const image = document.createElement("img");
      image.src = option.image;
      image.alt = "";
      image.width = 20;
      image.height = 20;
      image.className = "avatar";
      item.prepend(image);
    }

    if (option.hint) {
      const hint = document.createElement("span");
      hint.className = "hint";
      hint.textContent = ` ${option.hint}`;

      if (option.hintLang) {
        hint.lang = option.hintLang;
      }

      item.append(hint);
    }

    return item;
  }

  private move(delta: number): void {
    const count = this.options.length;
    this.active = this.active < 0 && delta < 0 ? count - 1 : (this.active + delta + count) % count;

    for (const [index, item] of [...this.list.children].entries()) {
      item.setAttribute("aria-selected", String(index === this.active));
    }

    const item = this.list.children[this.active];

    if (item) {
      this.field.setAttribute("aria-activedescendant", item.id);
      item.scrollIntoView({ block: "nearest" });
    }
  }

  private pick(option: Option<T>): void {
    this.hide();
    this.onPick(option);
  }

  private keydown(event: KeyboardEvent): void {
    if (!this.open || event.isComposing) {
      return;
    }

    switch (event.key) {
      case "ArrowDown":
      case "ArrowUp":
        event.preventDefault();
        this.move(event.key === "ArrowDown" ? 1 : -1);
        break;

      case "Enter": {
        const option = this.current;

        if (option) {
          event.preventDefault();
          event.stopImmediatePropagation();
          this.pick(option);
        }

        break;
      }

      case "Escape":
        event.preventDefault();
        event.stopPropagation();
        this.hide();
        break;

      case "Tab":
        this.hide();
        break;
    }
  }
}
