import { announce } from "../announce";
import { markSubmitted, removeDraft } from "../drafts";
import { debounce, storage } from "../utils";
import { collectFields, differs, readDraft, restoreFields, writeDraft, type Draft } from "./drafts";
import type { CfEditor } from "./editor-element";

interface TagInput extends HTMLElement {
  setTags(tags: string[]): void;
}

const dateFormat = new Intl.DateTimeFormat("de-DE", {
  dateStyle: "medium",
  timeStyle: "short",
});

const FORUM_LIMITS = [
  ["cf-editor", "min", "minLength"],
  ["cf-editor", "max", "maxLength"],
  ["cf-tag-input", "min", "minTags"],
  ["cf-tag-input", "max", "maxTags"],
] as const;

const restoreTagFields = (form: HTMLFormElement, tags: string[]): void => {
  const inputs = form.querySelectorAll<HTMLInputElement>('input[name="tags"]');

  for (const [index, input] of inputs.entries()) {
    input.value = tags[index] ?? "";
  }
};

export class CfPostingForm extends HTMLElement {
  form!: HTMLFormElement;
  private key = "";
  private store?: Storage;
  private dirty = false;
  private submitting = false;
  private initial = "";
  private stopAnswers?: () => void;
  private saveSoon?: ReturnType<typeof debounce>;

  connectedCallback(): void {
    if (!this.form && !this.setup()) {
      return;
    }

    window.addEventListener("beforeunload", this.warn);
    this.watchAnswers();
  }

  disconnectedCallback(): void {
    window.removeEventListener("beforeunload", this.warn);
    this.stopAnswers?.();
    this.stopAnswers = undefined;
  }

  get changed(): boolean {
    return this.dirty;
  }

  focusStart(): void {
    const empty = [...this.form.querySelectorAll<HTMLInputElement>("input[required]")].find(
      (input) => !input.value,
    );

    if (empty) {
      empty.focus();
      return;
    }

    this.querySelector<CfEditor>("cf-editor")?.focusWriting();
  }

  prefill(content: string): void {
    const textarea = this.form.querySelector<HTMLTextAreaElement>("textarea[name=content]");

    if (!textarea) {
      return;
    }

    textarea.value = content;
    textarea.dispatchEvent(new Event("input", { bubbles: true }));
    this.initial = JSON.stringify(collectFields(this.form));
    this.dirty = false;
    this.saveSoon?.cancel();
  }

  private watchAnswers(): void {
    if (!this.dataset.threadId || this.stopAnswers) return;

    let stopped = false;
    let unsubscribe: (() => void) | undefined;

    this.stopAnswers = () => {
      stopped = true;
      unsubscribe?.();
    };

    void import("../live/answers").then(({ watchAnswers }) => {
      if (!stopped) unsubscribe = watchAnswers(this);
    });
  }

  private setup(): boolean {
    const form = this.querySelector("form");

    if (!form) {
      return false;
    }

    this.form = form;
    this.key = this.dataset.draftKey ?? form.action;
    this.store = storage();

    queueMicrotask(() => {
      this.initial = JSON.stringify(collectFields(form));

      if (!this.hasAttribute("data-failed")) {
        this.offerDraft();
      }
    });

    form
      .querySelector('select[name="forum_id"]')
      ?.addEventListener("change", () => this.applyForumLimits());

    const save = debounce(() => this.save(), 1000);
    this.saveSoon = save;

    form.addEventListener("input", () => {
      this.dirty = JSON.stringify(collectFields(form)) !== this.initial;
      save();
    });

    form.addEventListener("submit", (event) => {
      if (this.submitting) {
        event.preventDefault();
        return;
      }

      save.cancel();
      this.save();
      this.submitting = true;
      markSubmitted(this.key);
      this.busy(true);
      announce("Beitrag wird gespeichert …");
    });

    form.addEventListener("keydown", (event) => {
      if (event.key === "Enter" && (event.ctrlKey || event.metaKey) && !event.isComposing) {
        event.preventDefault();
        form.requestSubmit();
      }
    });

    window.addEventListener("pageshow", () => {
      this.submitting = false;
      this.busy(false);
    });

    if (this.hasAttribute("data-failed")) {
      form.querySelector<HTMLElement>('[aria-invalid="true"]')?.focus();
    }

    return true;
  }

  private readonly warn = (event: BeforeUnloadEvent): void => {
    if (this.dirty && !this.submitting && this.isConnected) {
      event.preventDefault();
    }
  };

  private save(): void {
    if (!this.store) {
      return;
    }

    if (!this.dirty) {
      removeDraft(this.store, this.key);
      return;
    }

    const now = Date.now();
    writeDraft(this.store, this.key, collectFields(this.form), now);
    this.dispatchEvent(new CustomEvent<number>("cf:draft-saved", { detail: now }));
  }

  private busy(on: boolean): void {
    const button = this.form.querySelector<HTMLButtonElement>(
      "button[type=submit]:not([data-server-preview])",
    );

    if (!button) {
      return;
    }

    button.toggleAttribute("data-busy", on);

    if (on) {
      button.setAttribute("aria-disabled", "true");
    } else {
      button.removeAttribute("aria-disabled");
    }
  }

  private applyForumLimits(): void {
    const select = this.form.querySelector<HTMLSelectElement>('select[name="forum_id"]');
    const limits = select?.options[select.selectedIndex]?.dataset;

    if (!limits) {
      return;
    }

    for (const [selector, key, source] of FORUM_LIMITS) {
      const element = this.querySelector<HTMLElement>(selector);
      const value = limits[source];

      if (element && value !== undefined) {
        element.dataset[key] = value;
      }
    }
  }

  private restore(draft: Draft): void {
    const tags = restoreFields(this.form, draft.fields);
    this.applyForumLimits();
    const tagInput = this.querySelector<TagInput>("cf-tag-input");

    if (tagInput && "setTags" in tagInput) {
      tagInput.setTags(tags);
    } else {
      restoreTagFields(this.form, tags);
    }

    this.form.querySelector("textarea")?.dispatchEvent(new Event("input", { bubbles: true }));
  }

  private offerDraft(): void {
    const store = this.store;

    if (!store) {
      return;
    }

    const draft = readDraft(store, this.key);

    if (!draft || !differs(draft.fields, collectFields(this.form))) {
      return;
    }

    const text = document.createElement("p");
    text.textContent = `Es gibt einen nicht gespeicherten Entwurf vom ${dateFormat.format(draft.savedAt)}.`;

    const restore = document.createElement("button");
    restore.type = "button";
    restore.className = "cf-primary-btn";
    restore.textContent = "Entwurf wiederherstellen";

    const discard = document.createElement("button");
    discard.type = "button";
    discard.className = "cf-btn";
    discard.textContent = "Entwurf verwerfen";

    const banner = document.createElement("div");
    banner.className = "cf-draft-banner";
    banner.setAttribute("role", "status");
    banner.append(text, restore, discard);
    this.form.prepend(banner);

    restore.addEventListener("click", () => {
      this.restore(draft);
      banner.remove();
      announce("Entwurf wiederhergestellt");
      this.focusStart();
    });

    discard.addEventListener("click", () => {
      removeDraft(store, this.key);
      banner.remove();
      announce("Entwurf verworfen");
      this.focusStart();
    });
  }
}
