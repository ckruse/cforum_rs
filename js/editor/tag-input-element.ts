import { announce } from "../announce";
import { Combobox } from "../combobox";
import { debounce, getJson } from "../utils";
import { matchingTags, normalizeTag, resolveTag, suggestFromText, type TagChoice } from "./tags";

let tagList: Promise<TagChoice[]> | undefined;

const loadTags = (): Promise<TagChoice[]> => {
  tagList ??= getJson<TagChoice[]>("/api/tags").then((result) => (result.ok ? result.value : []));
  return tagList;
};

export class CfTagInput extends HTMLElement {
  private tags: string[] = [];
  private known: TagChoice[] = [];
  private chips!: HTMLUListElement;
  private input!: HTMLInputElement;
  private inputGroup!: HTMLElement;
  private values!: HTMLElement;
  private status!: HTMLElement;
  private suggestions!: HTMLElement;
  private combobox!: Combobox<string>;
  private max = 3;
  private min = 1;

  static readonly observedAttributes = ["data-min", "data-max"];

  attributeChangedCallback(): void {
    if (!this.chips) {
      return;
    }

    this.max = Number(this.dataset.max ?? 3);
    this.min = Number(this.dataset.min ?? 1);

    const help = this.querySelector("#tags-help");

    if (help) {
      help.textContent =
        this.min > 0
          ? `Mindestens ${this.min}, höchstens ${this.max} Tags.`
          : `Höchstens ${this.max} Tags.`;
    }

    this.render();
  }

  connectedCallback(): void {
    if (this.chips) {
      return;
    }

    const fieldset = this.querySelector("fieldset");
    const list = this.querySelector(".cf-form-tagslist");

    if (!fieldset || !list) {
      return;
    }

    this.max = Number(this.dataset.max ?? 3);
    this.min = Number(this.dataset.min ?? 1);
    this.tags = [...list.querySelectorAll<HTMLInputElement>('input[name="tags"]')]
      .map((input) => normalizeTag(input.value))
      .filter(Boolean);

    list.remove();
    this.classList.add("enhanced");
    this.build(fieldset);

    const textarea =
      this.closest("form")?.querySelector<HTMLTextAreaElement>("textarea[name=content]");

    if (textarea) {
      const fromText = debounce(() => void this.suggestFromText(textarea.value), 500);
      textarea.addEventListener("input", fromText);
      void this.suggestFromText(textarea.value);
    }

    void loadTags().then((tags) => {
      this.known = tags;
      this.render();
    });

    this.render();
  }

  setTags(tags: string[]): void {
    this.tags = [...new Set(tags.map(normalizeTag).filter(Boolean))].slice(0, this.max);
    this.render();
  }

  private build(fieldset: HTMLFieldSetElement): void {
    this.status = document.createElement("p");
    this.status.className = "cf-tag-status";
    this.status.id = "tags-status";

    this.chips = document.createElement("ul");
    this.chips.className = "cf-tag-chips";
    this.chips.setAttribute("aria-label", "Gewählte Tags");

    const label = document.createElement("label");
    label.htmlFor = "tags-new";
    label.textContent = "Tag hinzufügen";

    this.input = document.createElement("input");
    this.input.id = "tags-new";
    this.input.autocomplete = "off";
    this.input.autocapitalize = "none";
    this.input.spellcheck = false;
    this.input.maxLength = 250;
    this.input.setAttribute("aria-describedby", this.status.id);

    this.inputGroup = document.createElement("div");
    this.inputGroup.className = "cf-cgroup cf-tag-new";
    this.inputGroup.append(label, this.input);

    this.combobox = new Combobox<string>(this.input, "Passende Tags", (option) =>
      this.addTag(option.value),
    );
    this.inputGroup.append(this.combobox.list);

    this.suggestions = document.createElement("div");
    this.suggestions.className = "cf-tag-suggestions";
    this.suggestions.setAttribute("role", "group");
    this.suggestions.setAttribute("aria-label", "Vorgeschlagene Tags");
    this.suggestions.hidden = true;

    this.values = document.createElement("div");
    this.values.hidden = true;

    fieldset.append(this.chips, this.inputGroup, this.status, this.suggestions, this.values);

    this.input.addEventListener("keydown", (event) => this.keydown(event));
    this.input.addEventListener("input", () => void this.suggest());
    this.input.addEventListener("focus", () => void loadTags());
  }

  private addTag(name: string): void {
    const tag = resolveTag(this.known, name)?.tag_name.toLowerCase() ?? normalizeTag(name);

    this.input.value = "";
    this.combobox.hide();

    if (!tag || this.tags.includes(tag)) {
      return;
    }

    if (this.tags.length >= this.max) {
      announce(`Höchstens ${this.max} Tags möglich`);
      return;
    }

    this.tags.push(tag);
    this.render();
    announce(`Tag ${tag} hinzugefügt`);
    this.changed();

    if (this.tags.length < this.max) {
      this.input.focus();
    } else {
      this.chips.querySelector<HTMLButtonElement>("li:last-child button")?.focus();
    }
  }

  private removeTag(tag: string): void {
    this.tags = this.tags.filter((chosen) => chosen !== tag);
    this.render();
    announce(`Tag ${tag} entfernt`);
    this.changed();
    this.input.focus();
  }

  private changed(): void {
    this.input.dispatchEvent(new Event("input", { bubbles: true }));
  }

  private chip(tag: string): HTMLLIElement {
    const unknown = this.known.length > 0 && !resolveTag(this.known, tag);

    const name = document.createElement("span");
    name.textContent = tag;

    if (unknown) {
      const note = document.createElement("span");
      note.className = "note";
      note.textContent = " (unbekannt)";
      name.append(note);
    }

    const button = document.createElement("button");
    button.type = "button";
    button.textContent = "×";
    button.setAttribute("aria-label", `Tag ${tag} entfernen`);
    button.addEventListener("click", () => this.removeTag(tag));

    const item = document.createElement("li");
    item.className = "cf-tag-chip";
    item.classList.toggle("unknown", unknown);
    item.append(name, button);

    return item;
  }

  private hiddenInput(tag: string): HTMLInputElement {
    const input = document.createElement("input");
    input.type = "hidden";
    input.name = "tags";
    input.value = tag;

    return input;
  }

  private render(): void {
    this.chips.replaceChildren(...this.tags.map((tag) => this.chip(tag)));
    this.chips.hidden = this.tags.length === 0;
    this.values.replaceChildren(...this.tags.map((tag) => this.hiddenInput(tag)));

    const full = this.tags.length >= this.max;
    const missing = this.tags.length < this.min ? `, mindestens ${this.min} nötig` : "";

    this.inputGroup.hidden = full;
    this.status.textContent = `${this.tags.length} von höchstens ${this.max} Tags gewählt${missing}.`;
    this.input.setCustomValidity(
      this.tags.length < this.min ? `mindestens ${this.min} Tags nötig` : "",
    );

    if (full) {
      this.suggestions.hidden = true;
    }
  }

  private keydown(event: KeyboardEvent): void {
    if (event.isComposing) {
      return;
    }

    if (event.key === "Enter" || event.key === ",") {
      event.preventDefault();

      if (this.input.value.trim()) {
        this.addTag(this.input.value);
      }
    } else if (event.key === "Backspace" && this.input.value === "" && this.tags.length > 0) {
      this.chips.querySelector<HTMLButtonElement>("li:last-child button")?.focus();
    }
  }

  private async suggest(): Promise<void> {
    const value = this.input.value;

    if (!value.trim()) {
      this.combobox.hide();
      return;
    }

    const tags = await loadTags();

    if (value !== this.input.value) {
      return;
    }

    this.combobox.show(
      matchingTags(tags, value, this.tags).map(({ tag, via }) => ({
        label: tag.tag_name,
        hint: via ? `(Synonym: ${via})` : undefined,
        value: tag.tag_name,
      })),
    );
  }

  private suggestionButton(tag: TagChoice, text: string): HTMLButtonElement {
    const button = document.createElement("button");
    button.type = "button";
    button.className = "cf-btn";
    button.textContent = `${tag.tag_name} hinzufügen`;
    button.addEventListener("click", () => {
      this.addTag(tag.tag_name);
      void this.suggestFromText(text);
    });

    return button;
  }

  private async suggestFromText(text: string): Promise<void> {
    const tags = await loadTags();

    if (this.tags.length >= this.max) {
      this.suggestions.hidden = true;
      return;
    }

    const found = suggestFromText(tags, text, this.tags);
    this.suggestions.replaceChildren(...found.map((tag) => this.suggestionButton(tag, text)));

    if (found.length > 0) {
      const label = document.createElement("span");
      label.className = "label";
      label.textContent = "Vorschläge:";
      this.suggestions.prepend(label);
    }

    this.suggestions.hidden = found.length === 0;
  }
}
