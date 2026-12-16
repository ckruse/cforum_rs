import { debounce } from "../utils";
import { type Emoji, type EmojiGroup, loadEmoji, rank } from "./emoji";
import { recentEmoji, skinTone, storeRecentEmoji, storeSkinTone } from "./emoji-storage";
import { moveRovingFocus, rovingTarget } from "./roving-focus";

interface Category {
  label: string;
  emojis: Emoji[];
  radio: HTMLInputElement;
}

const TOUCH = "(pointer: coarse)";
const MIN_TERM_LENGTH = 2;
const SKIN_TONES = ["Standard", "hell", "mittelhell", "mittel", "mitteldunkel", "dunkel"];

const foundText = (count: number): string => {
  switch (count) {
    case 0:
      return "Keine Emojis gefunden";
    case 1:
      return "1 Emoji gefunden";
    default:
      return `${count} Emojis gefunden`;
  }
};

export class EmojiPicker {
  readonly element = document.createElement("div");
  private readonly search = document.createElement("input");
  private readonly tones = document.createElement("select");
  private readonly categoryList = document.createElement("fieldset");
  private readonly heading = document.createElement("h3");
  private readonly status = document.createElement("p");
  private readonly grid = document.createElement("div");
  private readonly name = document.createElement("p");
  private emojis: Emoji[] = [];
  private shown: Emoji[] = [];
  private categories: Category[] = [];
  private category?: Category;

  constructor(
    private readonly id: string,
    private readonly onPick: (emoji: string) => void,
  ) {
    this.element.className = "cf-emoji-picker";

    if (window.matchMedia(TOUCH).matches) {
      this.element.tabIndex = -1;
      this.element.toggleAttribute("autofocus", true);
    }

    this.buildSearch();
    this.buildTones();
    this.buildCategoryList();
    this.buildGrid();

    const controls = document.createElement("div");
    controls.className = "cf-emoji-controls";
    controls.append(
      this.labelled("Emoji suchen (deutsch oder englisch)", this.search),
      this.labelled("Hautfarbe", this.tones),
    );

    this.element.append(
      controls,
      this.categoryList,
      this.heading,
      this.status,
      this.grid,
      this.name,
    );
    this.element.addEventListener("keydown", (event) => {
      if (event.key === "Enter" && event.target instanceof HTMLInputElement) {
        event.preventDefault();
      }
    });
  }

  async load(): Promise<void> {
    this.status.textContent = "Emojis werden geladen …";

    try {
      const { emojis, groups } = await loadEmoji();
      this.emojis = emojis;
      this.buildCategories(groups);
    } catch {
      this.status.textContent = "Die Emojis konnten nicht geladen werden.";
      return;
    }

    this.render();

    if (document.activeElement === this.element) {
      this.category?.radio.focus();
    }
  }

  private labelled(text: string, control: HTMLElement): HTMLElement {
    const group = document.createElement("div");
    group.className = "cf-cgroup";

    const label = document.createElement("label");
    label.htmlFor = control.id;
    label.textContent = text;

    group.append(label, control);
    return group;
  }

  private buildSearch(): void {
    this.search.id = `${this.id}-emoji-search`;
    this.search.type = "text";
    this.search.autocomplete = "off";
    this.search.addEventListener(
      "input",
      debounce(() => this.render(), 150),
    );
  }

  private buildTones(): void {
    this.tones.id = `${this.id}-emoji-tone`;

    for (const [tone, label] of SKIN_TONES.entries()) {
      const option = document.createElement("option");
      option.value = String(tone);
      option.textContent = label;
      this.tones.append(option);
    }

    this.tones.value = String(skinTone());

    if (this.tones.selectedIndex === -1) {
      this.tones.selectedIndex = 0;
    }

    this.tones.addEventListener("change", () => {
      storeSkinTone(this.tones.selectedIndex);
      this.render();
    });
  }

  private buildCategoryList(): void {
    const legend = document.createElement("legend");
    legend.className = "visually-hidden";
    legend.textContent = "Kategorie";

    this.categoryList.className = "cf-emoji-categories";
    this.categoryList.hidden = true;
    this.categoryList.append(legend);
  }

  private buildCategories(groups: EmojiGroup[]): void {
    const byEmoji = new Map(this.emojis.map((entry) => [entry.emoji, entry]));
    const recent = recentEmoji().flatMap((emoji) => byEmoji.get(emoji) ?? []);

    if (recent.length > 0) {
      this.addCategory("Zuletzt benutzt", "🕘", recent);
    }

    for (const { id, label } of groups) {
      const emojis = this.emojis.filter((entry) => entry.group === id);
      this.addCategory(label, emojis[0]?.emoji ?? "", emojis);
    }

    this.category = this.categories[0];
    this.categoryList.hidden = false;
  }

  private addCategory(label: string, symbol: string, emojis: Emoji[]): void {
    const radio = document.createElement("input");
    radio.type = "radio";
    radio.name = `${this.id}-emoji-category`;
    radio.className = "visually-hidden";

    const icon = document.createElement("span");
    icon.setAttribute("aria-hidden", "true");
    icon.textContent = symbol;

    const text = document.createElement("span");
    text.className = "visually-hidden";
    text.textContent = label;

    const wrapper = document.createElement("label");
    wrapper.title = label;
    wrapper.append(radio, icon, text);
    this.categoryList.append(wrapper);

    const category = { label, emojis, radio };
    this.categories.push(category);

    radio.addEventListener("change", () => {
      this.category = category;
      this.search.value = "";
      this.render();
    });
  }

  private buildGrid(): void {
    this.heading.id = `${this.id}-emoji-heading`;
    this.status.className = "cf-emoji-status";
    this.status.setAttribute("role", "status");

    this.grid.className = "cf-emoji-grid";
    this.grid.setAttribute("role", "group");
    this.grid.setAttribute("aria-labelledby", this.heading.id);

    this.name.className = "cf-emoji-name";
    this.name.setAttribute("aria-hidden", "true");

    this.grid.addEventListener("click", (event) => this.pick(this.emojiAt(event)));
    this.grid.addEventListener("focusin", (event) => this.showName(this.emojiAt(event)));
    this.grid.addEventListener("pointerover", (event) => this.showName(this.emojiAt(event)));
    this.grid.addEventListener("keydown", (event) => this.navigate(event));
  }

  private render(): void {
    const term = this.search.value.trim();
    const searching = term.length >= MIN_TERM_LENGTH;

    for (const category of this.categories) {
      category.radio.checked = !searching && category === this.category;
    }

    if (searching) {
      this.shown = rank(this.emojis, term, Infinity);
      this.heading.textContent = "Suchergebnisse";
      this.status.textContent = foundText(this.shown.length);
    } else {
      this.shown = this.category?.emojis ?? [];
      this.heading.textContent = this.category?.label ?? "";
      this.status.textContent = "";
    }

    this.grid.replaceChildren(...this.shown.map((entry, index) => this.button(entry, index)));
    this.grid.scrollTop = 0;
    this.name.replaceChildren();
  }

  private button(entry: Emoji, index: number): HTMLButtonElement {
    const button = document.createElement("button");
    button.type = "button";
    button.tabIndex = index === 0 ? 0 : -1;
    button.dataset.index = String(index);
    button.setAttribute("aria-label", entry.label);
    button.textContent = this.toned(entry);

    return button;
  }

  private toned(entry: Emoji): string {
    return entry.skins[this.tones.selectedIndex - 1] ?? entry.emoji;
  }

  private emojiAt(event: Event): Emoji | undefined {
    const button = (event.target as Element).closest<HTMLButtonElement>("button");

    return button ? this.shown[Number(button.dataset.index)] : undefined;
  }

  private pick(entry: Emoji | undefined): void {
    if (!entry) {
      return;
    }

    storeRecentEmoji(entry.emoji);
    this.onPick(this.toned(entry));
  }

  private showName(entry: Emoji | undefined): void {
    if (!entry) {
      return;
    }

    this.name.textContent = entry.label;

    if (entry.hint) {
      const hint = document.createElement("span");
      hint.lang = "en";
      hint.textContent = ` ${entry.hint}`;
      this.name.append(hint);
    }
  }

  private navigate(event: KeyboardEvent): void {
    const items = [...this.grid.querySelectorAll("button")];
    const current = items.indexOf(event.target as HTMLButtonElement);

    if (current === -1) {
      return;
    }

    const next = this.gridTarget(event.key, current, items);

    if (next === -1) {
      return;
    }

    event.preventDefault();

    if (next < items.length) {
      moveRovingFocus(items, next);
    }
  }

  private gridTarget(key: string, current: number, items: HTMLElement[]): number {
    const columns = items.filter((item) => item.offsetTop === items[0]?.offsetTop).length;

    switch (key) {
      case "ArrowDown":
        return current + columns;
      case "ArrowUp":
        return current < columns ? current : current - columns;
      default:
        return rovingTarget(key, current, items.length);
    }
  }
}
