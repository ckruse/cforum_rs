import { Combobox, type Option } from "../combobox";
import { getJson } from "../utils";
import { applyEdit } from "./apply-edit";
import { caretOffset } from "./caret";
import { searchEmoji } from "./emoji";
import { storeRecentEmoji } from "./emoji-storage";
import { findTrigger, matchingSmileys, type Match } from "./triggers";

interface Suggestion {
  text: string;
  match: Match;
  pair?: boolean;
}

interface UserSuggestion {
  user_id: number;
  username: string;
  avatar: string | null;
}

const TYPOGRAPHY_KEY = "cf-editor-typography";
const WIDE = "(min-width: 48em)";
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

export const typographyEnabled = (): boolean => {
  try {
    return localStorage.getItem(TYPOGRAPHY_KEY) !== "off";
  } catch {
    return true;
  }
};

export const storeTypography = (enabled: boolean): void => {
  try {
    localStorage.setItem(TYPOGRAPHY_KEY, enabled ? "on" : "off");
  } catch {
    return;
  }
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

export class Suggestions {
  private readonly combobox: Combobox<Suggestion>;
  private abort?: AbortController;

  constructor(
    private readonly field: HTMLInputElement | HTMLTextAreaElement,
    private readonly participants?: () => string[],
  ) {
    this.combobox = new Combobox<Suggestion>(field, "Vorschläge", (option) =>
      this.accept(option.value),
    );
    field.after(this.combobox.list);

    field.addEventListener("keyup", (event) => void this.suggest(event as KeyboardEvent));
    field.addEventListener("click", () => this.combobox.hide());
  }

  get open(): boolean {
    return this.combobox.open;
  }

  private async suggest(event: KeyboardEvent): Promise<void> {
    if (IGNORED_KEYS.includes(event.key)) {
      return;
    }

    const { value, selectionStart, selectionEnd } = this.field;

    if (selectionStart === null || selectionStart !== selectionEnd) {
      this.combobox.hide();
      return;
    }

    const match = findTrigger(value.slice(0, selectionStart), {
      mentions: this.participants !== undefined,
      typography: typographyEnabled(),
    });

    if (!match) {
      this.combobox.hide();
      return;
    }

    this.abort?.abort();
    const abort = new AbortController();
    this.abort = abort;

    const options = await this.optionsFor(match, abort.signal);

    if (abort.signal.aborted) {
      return;
    }

    this.combobox.show(options, this.position(match.start), match.kind !== "typography");
  }

  private async optionsFor(match: Match, signal: AbortSignal): Promise<Option<Suggestion>[]> {
    switch (match.kind) {
      case "mention":
        return this.mentionOptions(match, signal);

      case "emoji":
        return (await searchEmoji(match.term)).map((emoji) => ({
          label: `${emoji.emoji} ${emoji.label}`,
          hint: emoji.hint,
          hintLang: "en",
          value: { text: emoji.emoji, match },
        }));

      case "smiley":
        return matchingSmileys(match.term).map(([key, emoji]) => ({
          label: `${emoji} ${key}`,
          value: { text: emoji, match },
        }));

      case "typography":
        return match.replacements.map((entry) => ({
          label: entry.replacement,
          hint: entry.name,
          value: { text: entry.replacement, match, pair: entry.pair },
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

    return mentionNames(this.participants?.() ?? [], found, match.term).map((name) => ({
      label: `@${name}`,
      value: { text: `@${name} `, match },
    }));
  }

  private position(at: number): { top: number; left: number } | undefined {
    if (!(this.field instanceof HTMLTextAreaElement) || !window.matchMedia(WIDE).matches) {
      return undefined;
    }

    const caret = caretOffset(this.field, at);

    return {
      top: this.field.offsetTop + Math.min(caret.top, this.field.clientHeight),
      left: this.field.offsetLeft + Math.min(caret.left, this.field.clientWidth - 200),
    };
  }

  private accept({ text, match, pair }: Suggestion): void {
    const end = this.field.selectionStart ?? this.field.value.length;
    const inside = pair ? 1 : text.length;

    if (match.kind === "emoji") {
      storeRecentEmoji(text);
    }

    applyEdit(this.field, {
      value: this.field.value.slice(0, match.start) + text + this.field.value.slice(end),
      start: match.start + inside,
      end: match.start + inside,
    });
  }
}
