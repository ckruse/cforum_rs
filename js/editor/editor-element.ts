import { announce } from "../announce";
import { Combobox, type Option } from "../combobox";
import { debounce, getJson, postFile } from "../utils";
import { caretOffset } from "./caret";
import { searchEmoji } from "./emoji";
import type { PreviewKind } from "./preview";
import * as ops from "./text-ops";
import { findTrigger, smileys, typography, type Match } from "./triggers";

interface Suggestion {
  text: string;
  match: Match;
}

interface UserSuggestion {
  user_id: number;
  username: string;
  avatar: string | null;
}

interface Tool {
  label: string;
  icon?: string;
  text?: string;
  shortcut?: string;
  needsUpload?: boolean;
  run: (editor: CfEditor) => void;
}

type CounterState = "short" | "ok" | "near" | "long";

const TYPOGRAPHY_KEY = "cf-editor-typography";
const WIDE = "(min-width: 48em)";
const SIDE_BY_SIDE = "(min-width: 60em)";
const HELP_URL = "https://wiki.selfhtml.org/wiki/SELFHTML:Forum/Formatierung_der_Beitr%C3%A4ge";
const IMAGE_TYPES = ["image/png", "image/jpeg", "image/gif", "image/svg+xml", "image/webp"];
const IGNORED_KEYS = [
  "ArrowUp",
  "ArrowDown",
  "Enter",
  "Escape",
  "Tab",
  "Shift",
  "Control",
  "Alt",
  "Meta",
];
const LANGUAGES = [
  "html",
  "css",
  "javascript",
  "typescript",
  "php",
  "sql",
  "json",
  "bash",
  "python",
  "markdown",
];

const TOOLS: Tool[] = [
  {
    label: "Fett",
    icon: "bold",
    shortcut: "B",
    run: (editor) => editor.edit((state) => ops.toggleInline(state, "**", "fetter Text")),
  },
  {
    label: "Kursiv",
    icon: "italic",
    shortcut: "I",
    run: (editor) => editor.edit((state) => ops.toggleInline(state, "*", "kursiver Text")),
  },
  {
    label: "Durchgestrichen",
    icon: "strikethrough",
    run: (editor) => editor.edit((state) => ops.toggleInline(state, "~~", "Text")),
  },
  {
    label: "Überschrift",
    icon: "header",
    run: (editor) => editor.edit(ops.toggleHeading),
  },
  {
    label: "Link",
    icon: "link",
    shortcut: "K",
    run: (editor) => editor.openLinkDialog(),
  },
  {
    label: "Bild",
    icon: "image",
    needsUpload: true,
    run: (editor) => editor.openImageDialog(),
  },
  {
    label: "Liste",
    icon: "list-ul",
    run: (editor) => editor.edit(ops.toggleList),
  },
  {
    label: "Nummerierte Liste",
    icon: "list-ol",
    run: (editor) => editor.edit(ops.toggleNumberedList),
  },
  { label: "Code", icon: "code", run: (editor) => editor.edit(ops.toggleCode) },
  { label: "Codeblock", text: "{ }", run: (editor) => editor.openCodeDialog() },
  {
    label: "Zitat",
    icon: "quote-left",
    run: (editor) => editor.edit(ops.toggleQuote),
  },
  {
    label: "Emoji",
    icon: "smile-o",
    run: (editor) => editor.openEmojiDialog(),
  },
];

let editors = 0;

export const imageProblem = (file: File, maxBytes: number): string | undefined => {
  if (!IMAGE_TYPES.includes(file.type)) {
    return "Das ist kein Bild im Format PNG, JPEG, GIF, SVG oder WebP.";
  }

  if (file.size > maxBytes) {
    return `Das Bild ist zu groß (höchstens ${Math.floor(maxBytes / (1024 * 1024))} MB).`;
  }

  return undefined;
};

export const firstFile = (data: DataTransfer | null): File | undefined => data?.files?.[0];

const carriesFiles = (event: DragEvent): boolean =>
  Array.from(event.dataTransfer?.types ?? []).includes("Files");

export const applyEdit = (textarea: HTMLTextAreaElement, next: ops.Edit): void => {
  const old = textarea.value;
  let prefix = 0;

  while (prefix < old.length && prefix < next.value.length && old[prefix] === next.value[prefix]) {
    prefix++;
  }

  let suffix = 0;

  while (
    suffix < old.length - prefix &&
    suffix < next.value.length - prefix &&
    old[old.length - 1 - suffix] === next.value[next.value.length - 1 - suffix]
  ) {
    suffix++;
  }

  const replacement = next.value.slice(prefix, next.value.length - suffix);

  textarea.focus();
  textarea.setSelectionRange(prefix, old.length - suffix);

  const done =
    replacement === ""
      ? prefix === old.length - suffix || document.execCommand("delete")
      : document.execCommand("insertText", false, replacement);

  if (!done || textarea.value !== next.value) {
    textarea.value = next.value;
    textarea.dispatchEvent(new Event("input", { bubbles: true }));
  }

  textarea.setSelectionRange(next.start, next.end);
};

export const mentionNames = (
  participants: string[],
  found: string[],
  term: string,
  limit = 10,
): string[] => {
  const prefix = term.toLowerCase();
  const fromThread = participants.filter((name) => name.toLowerCase().startsWith(prefix));

  return [...new Set([...fromThread, ...found])].slice(0, limit);
};

export const counterState = (length: number, min: number, max: number): CounterState => {
  if (length < min) {
    return "short";
  }

  if (length >= max) {
    return "long";
  }

  if (length >= max * 0.8) {
    return "near";
  }

  return "ok";
};

const typographyEnabled = (): boolean => {
  try {
    return localStorage.getItem(TYPOGRAPHY_KEY) !== "off";
  } catch {
    return true;
  }
};

const storeTypography = (enabled: boolean): void => {
  try {
    localStorage.setItem(TYPOGRAPHY_KEY, enabled ? "on" : "off");
  } catch {
    return;
  }
};

const toolbarTarget = (key: string, current: number, count: number): number => {
  switch (key) {
    case "ArrowRight":
      return (current + 1) % count;
    case "ArrowLeft":
      return (current - 1 + count) % count;
    case "Home":
      return 0;
    case "End":
      return count - 1;
    default:
      return -1;
  }
};

export class CfEditor extends HTMLElement {
  textarea!: HTMLTextAreaElement;
  private combobox!: Combobox<Suggestion>;
  private counter!: HTMLElement;
  private previewContent?: HTMLElement;
  private suggestAbort?: AbortController;
  private previewAbort?: AbortController;
  private lastAnnounced = "";
  private dropzone?: HTMLElement;
  private uploadStatus?: HTMLElement;
  private dragDepth = 0;
  private dragWatch?: AbortController;

  connectedCallback(): void {
    if (!this.textarea && !this.setup()) {
      return;
    }

    this.watchDrags();
  }

  disconnectedCallback(): void {
    this.dragWatch?.abort();
  }

  private setup(): boolean {
    const textarea = this.querySelector("textarea");

    if (!textarea) {
      return false;
    }

    this.textarea = textarea;
    editors += 1;
    this.id ||= `cf-editor-${editors}`;

    this.classList.add("enhanced");
    this.buildToolbar();
    this.buildCounter();
    this.buildSuggestions();
    this.buildPreview();
    this.buildDropzone();

    textarea.addEventListener("input", () => {
      this.updateCounter();
      this.schedulePreview();
    });
    textarea.addEventListener("keyup", (event) => void this.suggest(event));
    textarea.addEventListener("click", () => this.combobox.hide());
    textarea.addEventListener("keydown", (event) => this.shortcuts(event));
    textarea.addEventListener("keydown", (event) => this.continueList(event));
    textarea.addEventListener("paste", (event) => this.pasteImage(event));
    textarea.addEventListener("paste", (event) => this.pasteLink(event));

    return true;
  }

  private get uploadLimit(): number | undefined {
    const limit = Number(this.dataset.uploadMax);
    return limit > 0 ? limit : undefined;
  }

  private get previewKind(): PreviewKind | undefined {
    const kind = this.dataset.preview;
    return kind === "posting" || kind === "mail" ? kind : undefined;
  }

  focusWriting(): void {
    const position = ops.writingPosition(this.textarea.value);
    this.textarea.focus();
    this.textarea.setSelectionRange(position, position);
  }

  edit(transform: (state: ops.Edit) => ops.Edit): void {
    const { value, selectionStart: start, selectionEnd: end } = this.textarea;
    applyEdit(this.textarea, transform({ value, start, end }));
  }

  private pasteImage(event: ClipboardEvent): void {
    if (!this.uploadLimit) {
      return;
    }

    const file = firstFile(event.clipboardData);

    if (!file) {
      return;
    }

    event.preventDefault();
    this.offerImage(file);
  }

  private pasteLink(event: ClipboardEvent): void {
    if (event.defaultPrevented) {
      return;
    }

    const { value, selectionStart: start, selectionEnd: end } = this.textarea;
    const pasted = event.clipboardData?.getData("text/plain") ?? "";
    const next = ops.linkFromPaste({ value, start, end }, pasted);

    if (!next) {
      return;
    }

    event.preventDefault();
    applyEdit(this.textarea, next);
    announce("Link eingefügt");
  }

  private continueList(event: KeyboardEvent): void {
    if (
      event.key !== "Enter" ||
      event.isComposing ||
      event.defaultPrevented ||
      this.combobox.open
    ) {
      return;
    }

    if (event.shiftKey || event.ctrlKey || event.metaKey || event.altKey) {
      return;
    }

    const { value, selectionStart: start, selectionEnd: end } = this.textarea;
    const next = ops.continueBlock({ value, start, end });

    if (!next) {
      return;
    }

    event.preventDefault();
    applyEdit(this.textarea, next);
  }

  private participants(): string[] {
    const names = [...document.querySelectorAll(".author")]
      .filter((element) => element.querySelector("img.avatar"))
      .map((element) => element.textContent?.trim() ?? "")
      .filter((name) => name && name !== this.dataset.currentUser);

    return [...new Set(names)];
  }

  private buildToolbar(): void {
    const toolbar = document.createElement("div");
    toolbar.className = "cf-editor-toolbar";
    toolbar.setAttribute("role", "toolbar");
    toolbar.setAttribute("aria-label", "Formatierung");
    toolbar.setAttribute("aria-controls", this.textarea.id);

    const tools = TOOLS.filter((tool) => !tool.needsUpload || this.uploadLimit);
    const buttons = tools.map((tool) => this.toolButton(tool));
    const items: HTMLElement[] = [this.helpLink(), ...buttons, this.typographyButton()];

    items[0]?.setAttribute("tabindex", "0");
    toolbar.append(...items);
    toolbar.addEventListener("keydown", (event) => {
      const current = items.indexOf(document.activeElement as HTMLElement);

      if (current === -1) {
        return;
      }

      const next = toolbarTarget(event.key, current, items.length);

      if (next === -1) {
        return;
      }

      event.preventDefault();

      for (const [index, item] of items.entries()) {
        item.tabIndex = index === next ? 0 : -1;
      }

      items[next]?.focus();
    });

    this.textarea.before(toolbar);
  }

  private toolButton(tool: Tool): HTMLButtonElement {
    const button = document.createElement("button");
    button.type = "button";
    button.tabIndex = -1;
    button.title = tool.shortcut ? `${tool.label} (Strg+${tool.shortcut})` : tool.label;

    if (tool.shortcut) {
      button.setAttribute("aria-keyshortcuts", `Control+${tool.shortcut} Meta+${tool.shortcut}`);
    }

    if (tool.icon) {
      const icon = document.createElement("img");
      icon.src = `${this.dataset.icons ?? "/assets/images/"}${tool.icon}.svg`;
      icon.alt = "";

      const label = document.createElement("span");
      label.className = "visually-hidden";
      label.textContent = tool.label;

      button.append(icon, label);
    } else {
      button.setAttribute("aria-label", tool.label);
      button.textContent = tool.text ?? tool.label;
    }

    button.addEventListener("click", () => tool.run(this));
    return button;
  }

  private typographyButton(): HTMLButtonElement {
    const button = document.createElement("button");
    button.type = "button";
    button.tabIndex = -1;
    button.className = "cf-editor-typography";
    button.textContent = "„…“";
    button.title = "Typografische Vorschläge (z. B. … für ...)";
    button.setAttribute("aria-label", "Typografische Vorschläge");
    button.setAttribute("aria-pressed", String(typographyEnabled()));
    button.addEventListener("click", () => {
      const enabled = !typographyEnabled();
      storeTypography(enabled);
      button.setAttribute("aria-pressed", String(enabled));
    });

    return button;
  }

  private helpLink(): HTMLAnchorElement {
    const help = document.createElement("a");
    help.href = HELP_URL;
    help.className = "cf-editor-help";
    help.tabIndex = -1;
    help.title = "Hilfe zur Formatierung (Wiki)";

    const mark = document.createElement("span");
    mark.setAttribute("aria-hidden", "true");
    mark.textContent = "?";

    const label = document.createElement("span");
    label.className = "visually-hidden";
    label.textContent = "Hilfe zur Formatierung (Wiki)";

    help.append(mark, label);
    return help;
  }

  private shortcuts(event: KeyboardEvent): void {
    if (!(event.ctrlKey || event.metaKey) || event.altKey || event.shiftKey) {
      return;
    }

    const key = event.key.toLowerCase();
    const tool = TOOLS.find((candidate) => candidate.shortcut?.toLowerCase() === key);

    if (!tool) {
      return;
    }

    event.preventDefault();
    tool.run(this);
  }

  private buildCounter(): void {
    this.counter = document.createElement("span");
    this.counter.className = "cf-editor-counter";
    this.counter.id = `${this.id}-counter`;
    this.querySelector(".cf-editor-toolbar")?.append(this.counter);

    this.textarea.removeAttribute("maxlength");
    this.textarea.removeAttribute("minlength");

    const described = this.textarea.getAttribute("aria-describedby");
    this.textarea.setAttribute(
      "aria-describedby",
      described ? `${described} ${this.counter.id}` : this.counter.id,
    );

    this.updateCounter();

    const draftStatus = document.createElement("p");
    draftStatus.className = "cf-editor-draft-status";
    draftStatus.hidden = true;
    this.textarea.after(draftStatus);

    const time = new Intl.DateTimeFormat("de-DE", { timeStyle: "short" });

    this.closest("cf-posting-form")?.addEventListener("cf:draft-saved", (event) => {
      const saved = (event as CustomEvent<number>).detail;
      draftStatus.textContent = `Entwurf gespeichert um ${time.format(saved)}`;
      draftStatus.hidden = false;
    });
  }

  private updateCounter(): void {
    const min = Number(this.dataset.min ?? 0);
    const max = Number(this.dataset.max) || Infinity;
    const length = [...this.textarea.value].length;

    const visible = document.createElement("span");
    visible.setAttribute("aria-hidden", "true");
    visible.textContent = length.toLocaleString("de-DE");

    const spoken = document.createElement("span");
    spoken.className = "visually-hidden";
    spoken.textContent =
      max === Infinity
        ? `${length.toLocaleString("de-DE")} Zeichen`
        : `${length.toLocaleString("de-DE")} von höchstens ${max.toLocaleString("de-DE")} Zeichen`;

    this.counter.replaceChildren(visible, spoken);
    this.counter.title = spoken.textContent;

    const state = counterState(length, min, max);
    this.counter.dataset.state = state;

    if (state === this.lastAnnounced) {
      return;
    }

    if (
      (this.lastAnnounced !== "" || state !== "short") &&
      document.activeElement === this.textarea
    ) {
      announce(this.counterText(state, length, min, max));
    }

    this.lastAnnounced = state;
  }

  private counterText(state: CounterState, length: number, min: number, max: number): string {
    switch (state) {
      case "short":
        return `Noch zu kurz: mindestens ${min} Zeichen`;
      case "ok":
        return "Länge in Ordnung";
      case "near":
        return "Fast die Höchstlänge erreicht";
      case "long":
        return length > max ? `Zu lang: höchstens ${max} Zeichen` : "Höchstlänge erreicht";
    }
  }

  private buildSuggestions(): void {
    this.combobox = new Combobox<Suggestion>(this.textarea, "Vorschläge", (option) =>
      this.accept(option.value),
    );
    this.textarea.after(this.combobox.list);
  }

  private async suggest(event: KeyboardEvent): Promise<void> {
    if (IGNORED_KEYS.includes(event.key)) {
      return;
    }

    const { value, selectionStart, selectionEnd } = this.textarea;

    if (selectionStart !== selectionEnd) {
      this.combobox.hide();
      return;
    }

    const match = findTrigger(value.slice(0, selectionStart), typographyEnabled());

    if (!match) {
      this.combobox.hide();
      return;
    }

    this.suggestAbort?.abort();
    const abort = new AbortController();
    this.suggestAbort = abort;

    const options = await this.optionsFor(match, abort.signal);

    if (abort.signal.aborted) {
      return;
    }

    this.combobox.show(options, this.position(match.start));
  }

  private async optionsFor(match: Match, signal: AbortSignal): Promise<Option<Suggestion>[]> {
    switch (match.kind) {
      case "mention":
        return this.mentionOptions(match, signal);

      case "emoji":
        return (await searchEmoji(match.term)).map((emoji) => ({
          label: `${emoji.emoji} ${emoji.label}`,
          value: { text: emoji.emoji, match },
        }));

      case "smiley": {
        const emoji = smileys[match.term];

        if (!emoji) {
          return [];
        }

        return [
          {
            label: `${emoji} statt ${match.term}`,
            value: { text: emoji, match },
          },
        ];
      }

      case "typography":
        return typography
          .filter(([sequence]) => sequence === match.term)
          .map(([, replacement, name]) => ({
            label: replacement,
            hint: name,
            value: { text: replacement, match },
          }));
    }
  }

  private async mentionOptions(match: Match, signal: AbortSignal): Promise<Option<Suggestion>[]> {
    await new Promise((resolve) => setTimeout(resolve, 250));

    if (signal.aborted) {
      return [];
    }

    const users = await getJson<UserSuggestion[]>(
      `/api/users?s=${encodeURIComponent(match.term)}&match=prefix`,
      signal,
    );
    const found = users.ok ? users.value.map((user) => user.username) : [];

    return mentionNames(this.participants(), found, match.term).map((name) => ({
      label: `@${name}`,
      value: { text: `@${name} `, match },
    }));
  }

  private position(at: number): { top: number; left: number } | undefined {
    if (!window.matchMedia(WIDE).matches) {
      return undefined;
    }

    const caret = caretOffset(this.textarea, at);

    return {
      top: this.textarea.offsetTop + Math.min(caret.top, this.textarea.clientHeight),
      left: this.textarea.offsetLeft + Math.min(caret.left, this.textarea.clientWidth - 200),
    };
  }

  private accept({ text, match }: Suggestion): void {
    const end = this.textarea.selectionStart;
    const inside = match.kind === "typography" && text.length === 2 ? 1 : text.length;

    applyEdit(this.textarea, {
      value: this.textarea.value.slice(0, match.start) + text + this.textarea.value.slice(end),
      start: match.start + inside,
      end: match.start + inside,
    });
  }

  private dialog(
    title: string,
    fields: HTMLElement[],
    submit: string,
    onSubmit: (form: HTMLFormElement) => void,
  ): void {
    const dialog = document.createElement("dialog");
    dialog.className = "cf-editor-dialog";

    const heading = document.createElement("h2");
    heading.id = `${this.id}-dialog-title`;
    heading.textContent = title;
    dialog.setAttribute("aria-labelledby", heading.id);

    const form = document.createElement("form");
    form.method = "dialog";
    form.className = "cf-form";

    const actions = document.createElement("p");
    actions.className = "form-actions";

    const ok = document.createElement("button");
    ok.className = "cf-primary-btn";
    ok.value = "ok";
    ok.textContent = submit;

    const cancel = document.createElement("button");
    cancel.className = "cf-btn";
    cancel.value = "cancel";
    cancel.formNoValidate = true;
    cancel.textContent = "Abbrechen";

    actions.append(ok, cancel);
    form.append(...fields, actions);
    dialog.append(heading, form);

    const selection = {
      start: this.textarea.selectionStart,
      end: this.textarea.selectionEnd,
    };

    dialog.addEventListener("close", () => {
      this.textarea.focus();
      this.textarea.setSelectionRange(selection.start, selection.end);

      if (dialog.returnValue === "ok") {
        onSubmit(form);
      }

      dialog.remove();
    });

    document.body.append(dialog);
    dialog.showModal();
  }

  private field(
    name: string,
    label: string,
    value: string,
    type = "text",
    required = false,
  ): HTMLElement {
    const group = document.createElement("div");
    group.className = "cf-cgroup";

    const input = document.createElement("input");
    input.id = `${this.id}-${name}`;
    input.name = name;
    input.type = type;
    input.value = value;
    input.required = required;

    const labelElement = document.createElement("label");
    labelElement.htmlFor = input.id;
    labelElement.textContent = label;

    group.append(labelElement, input);
    return group;
  }

  openLinkDialog(): void {
    const { value, selectionStart, selectionEnd } = this.textarea;
    const selected = value.slice(selectionStart, selectionEnd);
    const isUrl = /^https?:\/\//.test(selected);

    this.dialog(
      "Link einfügen",
      [
        this.field("text", "Linktext", isUrl ? "" : selected),
        this.field("url", "Adresse", isUrl ? selected : "https://", "url", true),
      ],
      "Link einfügen",
      (form) => {
        const data = new FormData(form);
        const text = String(data.get("text") ?? "");
        const url = String(data.get("url") ?? "");

        this.edit((state) => ops.insertLink(state, text, url));
      },
    );
  }

  openCodeDialog(): void {
    const language = this.field("language", "Sprache (optional)", "");
    const input = language.querySelector("input");

    const list = document.createElement("datalist");
    list.id = `${this.id}-languages`;

    for (const name of LANGUAGES) {
      const option = document.createElement("option");
      option.value = name;
      list.append(option);
    }

    input?.setAttribute("list", list.id);
    language.append(list);

    this.dialog("Codeblock einfügen", [language], "Codeblock einfügen", (form) => {
      const chosen = String(new FormData(form).get("language") ?? "")
        .trim()
        .toLowerCase()
        .replace(/[^\w#+-]/g, "");

      this.edit((state) => ops.toggleCodeBlock(state, chosen));
    });
  }

  openEmojiDialog(): void {
    const group = this.field("emoji", "Emoji suchen (z. B. lachen, Herz, Daumen)", "");
    const input = group.querySelector("input");

    if (!input) {
      return;
    }

    let chosen = "";

    const combobox = new Combobox<string>(input, "Gefundene Emojis", (option) => {
      chosen = option.value;
      input.value = option.label;
      input.form?.requestSubmit(input.form.querySelector<HTMLButtonElement>("button[value=ok]"));
    });

    combobox.list.classList.add("in-dialog");
    group.append(combobox.list);

    const search = debounce(async () => {
      const term = input.value.trim();
      chosen = "";

      if (term.length < 2) {
        combobox.hide();
        return;
      }

      const found = await searchEmoji(term);
      combobox.show(
        found.map((emoji) => ({
          label: `${emoji.emoji} ${emoji.label}`,
          value: emoji.emoji,
        })),
      );
    }, 150);

    input.addEventListener("input", search);

    this.dialog("Emoji einfügen", [group], "Einfügen", () => {
      const emoji = chosen || combobox.current?.value;

      if (emoji) {
        this.edit((state) => ops.insertText(state, emoji));
      }
    });
  }

  private buildDropzone(): void {
    if (!this.uploadLimit) {
      return;
    }

    this.uploadStatus = document.createElement("p");
    this.uploadStatus.className = "cf-editor-upload-status";
    this.uploadStatus.hidden = true;

    const label = document.createElement("span");
    label.textContent = "Bild hier ablegen oder hier klicken, um es hochzuladen";

    const button = document.createElement("button");
    button.type = "button";
    button.append(label);
    button.addEventListener("click", () => this.openImageDialog());

    this.dropzone = document.createElement("div");
    this.dropzone.className = "cf-dropzone";
    this.dropzone.append(button);
    this.dropzone.addEventListener("drop", (event) => {
      const file = firstFile(event.dataTransfer);

      if (file) {
        this.offerImage(file);
      }
    });

    this.textarea.after(this.dropzone, this.uploadStatus);
  }

  private watchDrags(): void {
    if (!this.dropzone) {
      return;
    }

    this.dragWatch = new AbortController();
    const { signal } = this.dragWatch;

    this.dragDepth = 0;
    this.dropzone.classList.remove("dragging");

    window.addEventListener("dragenter", (event) => this.dragChange(event, 1), { signal });
    window.addEventListener("dragleave", (event) => this.dragChange(event, -1), { signal });
    window.addEventListener(
      "dragover",
      (event) => {
        if (carriesFiles(event)) {
          event.preventDefault();
        }
      },
      { signal },
    );
    window.addEventListener(
      "drop",
      (event) => {
        if (carriesFiles(event)) {
          event.preventDefault();
        }

        this.dragDepth = 0;
        this.dropzone?.classList.remove("dragging");
      },
      { signal },
    );
  }

  private dragChange(event: DragEvent, change: number): void {
    if (!carriesFiles(event)) {
      return;
    }

    event.preventDefault();
    this.dragDepth = Math.max(0, this.dragDepth + change);
    this.dropzone?.classList.toggle("dragging", this.dragDepth > 0);
  }

  private showUploadStatus(text: string, state: "loading" | "error" | "done"): void {
    this.dropzone?.classList.toggle("loading", state === "loading");

    if (this.uploadStatus) {
      this.uploadStatus.textContent = state === "done" ? "" : text;
      this.uploadStatus.hidden = state === "done";
      this.uploadStatus.dataset.state = state;
    }

    announce(text);
  }

  private offerImage(file: File): void {
    const problem = imageProblem(file, this.uploadLimit ?? Infinity);

    if (problem) {
      this.showUploadStatus(problem, "error");
    } else {
      this.openImageDialog(file);
    }
  }

  openImageDialog(given?: File): void {
    const maxBytes = this.uploadLimit ?? Infinity;
    let file = given;

    const preview = document.createElement("img");
    preview.className = "cf-dropzone-thumbnail";
    preview.alt = "";

    const showPreview = (chosen: File): void => {
      const reader = new FileReader();
      reader.addEventListener("load", () => {
        preview.src = String(reader.result);
      });
      reader.readAsDataURL(chosen);
    };

    if (given) {
      showPreview(given);
    }

    const fields: HTMLElement[] = [];

    if (!given) {
      const group = this.field("image", "Bild auswählen", "", "file", true);
      const input = group.querySelector("input");

      input?.setAttribute("accept", IMAGE_TYPES.join(","));
      input?.addEventListener("change", () => {
        file = input.files?.[0];
        const problem = file && imageProblem(file, maxBytes);

        input.setCustomValidity(problem ?? "");
        input.reportValidity();
        preview.removeAttribute("src");

        if (file && !problem) {
          showPreview(file);
        }
      });

      fields.push(group);
    }

    fields.push(
      preview,
      this.field("description", "Bild-Beschreibung", "", "text", true),
      this.field("title", "Bild-Titel (optional)", ""),
    );

    this.dialog("Bild hinzufügen", fields, "Bild hinzufügen", (form) => {
      const data = new FormData(form);

      if (file) {
        void this.uploadImage(file, String(data.get("description")), String(data.get("title")));
      }
    });
  }

  private async uploadImage(file: File, description: string, title: string): Promise<void> {
    this.showUploadStatus("Bild wird hochgeladen …", "loading");

    const body = new FormData();
    body.append("image", file);

    const result = await postFile<{ location: string }>("/api/images", body);

    if (!result.ok) {
      this.showUploadStatus(result.error ?? "Das Bild konnte nicht hochgeladen werden.", "error");
      return;
    }

    const { location } = result.value;
    const path = new URL(location, window.location.href).pathname;
    this.edit((state) => ops.insertImage(state, path, description, title));
    this.showUploadStatus("Bild eingefügt", "done");
  }

  private buildPreview(): void {
    if (!this.previewKind) {
      return;
    }

    const write = document.createElement("button");
    write.type = "button";
    write.textContent = "Schreiben";

    const show = document.createElement("button");
    show.type = "button";
    show.textContent = "Vorschau";

    const switcher = document.createElement("div");
    switcher.className = "cf-editor-views";
    switcher.setAttribute("role", "group");
    switcher.setAttribute("aria-label", "Ansicht");
    switcher.append(write, show);

    const heading = document.createElement("h2");
    heading.id = `${this.id}-preview-title`;
    heading.className = "cf-editor-preview-title";
    heading.textContent = "Vorschau";

    this.previewContent = document.createElement("div");
    this.previewContent.className = "cf-posting-content";

    const box = document.createElement("section");
    box.className = "cf-editor-preview";
    box.setAttribute("aria-labelledby", heading.id);
    box.append(heading, this.previewContent);

    const setView = (view: "write" | "preview"): void => {
      this.dataset.view = view;
      write.setAttribute("aria-pressed", String(view === "write"));
      show.setAttribute("aria-pressed", String(view === "preview"));

      if (view === "preview") {
        void this.updatePreview();
      }
    };

    write.addEventListener("click", () => {
      setView("write");
      this.textarea.focus();
    });
    show.addEventListener("click", () => setView("preview"));
    setView("write");

    this.textarea.addEventListener("invalid", (event) => {
      if (this.dataset.view !== "preview" || window.matchMedia(SIDE_BY_SIDE).matches) {
        return;
      }

      event.preventDefault();
      setView("write");
      requestAnimationFrame(() => this.textarea.reportValidity());
    });

    this.querySelector(".cf-editor-toolbar")?.before(switcher);
    this.append(box);

    const serverPreview =
      this.closest("form")?.querySelector<HTMLButtonElement>("[data-server-preview]");

    if (serverPreview) {
      serverPreview.hidden = true;
    }

    window.matchMedia(SIDE_BY_SIDE).addEventListener("change", () => this.schedulePreview());
    this.schedulePreview();
  }

  private previewVisible(): boolean {
    return this.dataset.view === "preview" || window.matchMedia(SIDE_BY_SIDE).matches;
  }

  private readonly schedulePreview = debounce(() => {
    if (this.previewVisible()) {
      void this.updatePreview();
    }
  }, 400);

  private async updatePreview(): Promise<void> {
    const kind = this.previewKind;
    const target = this.previewContent;

    if (!kind || !target) {
      return;
    }

    this.previewAbort?.abort();
    const abort = new AbortController();
    this.previewAbort = abort;

    const { renderPreview } = await import("./preview");
    await renderPreview(target, this.textarea.value, kind, abort.signal);
  }
}
