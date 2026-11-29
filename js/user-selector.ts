import { announce } from "./announce";
import { Combobox } from "./combobox";
import { userSelectorInputSelector } from "./selectors";

export interface FoundUser {
  user_id: number;
  username: string;
  avatar: string | null;
}

export type FindUsers = (term: string, signal: AbortSignal) => Promise<FoundUser[] | undefined>;

const SEARCH_DELAY = 300;
const NOTHING_FOUND = "Keine Benutzer gefunden.";

let selectors = 0;

export const findUsers = async (
  term: string,
  signal: AbortSignal,
  includeSelf = false,
): Promise<FoundUser[] | undefined> => {
  const self = includeSelf ? "&self=true" : "";

  try {
    const response = await fetch(`/api/users?s=${encodeURIComponent(term)}${self}`, {
      signal,
      credentials: "same-origin",
      headers: { accept: "application/json" },
    });

    return response.ok ? ((await response.json()) as FoundUser[]) : undefined;
  } catch {
    return undefined;
  }
};

export const findWithSelf: FindUsers = (term, signal) => findUsers(term, signal, true);

export class UserSelector {
  private readonly chosen = document.createElement("div");
  private readonly avatar = document.createElement("img");
  private readonly name = document.createElement("span");
  private readonly change = document.createElement("button");
  private readonly status = document.createElement("p");
  private readonly combobox: Combobox<FoundUser>;
  private found: FoundUser[] = [];
  private controller: AbortController | undefined;
  private timer: ReturnType<typeof setTimeout> | undefined;

  constructor(
    private readonly input: HTMLInputElement,
    private readonly find: FindUsers = findUsers,
  ) {
    selectors += 1;

    this.combobox = new Combobox<FoundUser>(input, "Gefundene Benutzer", (option) =>
      this.choose(option.value),
    );

    this.buildChosen();

    this.status.className = "cf-user-selector-status";
    this.status.textContent = NOTHING_FOUND;
    this.status.hidden = true;

    input.parentElement?.classList.add("cf-user-selector-field");
    input.after(this.combobox.list, this.status, this.chosen);

    input.addEventListener("input", () => this.scheduleLookup());
    input.addEventListener("keydown", (event) => this.keydown(event));

    const avatar = input.dataset.avatar;

    if (avatar && input.value) {
      this.show(input.value, avatar);
    }
  }

  async lookup(term: string): Promise<void> {
    this.controller?.abort();
    this.found = [];
    this.status.hidden = true;

    if (!term) {
      this.combobox.hide();
      return;
    }

    const controller = new AbortController();
    this.controller = controller;

    const found = await this.find(term, controller.signal);

    if (controller.signal.aborted || !found || document.activeElement !== this.input) {
      return;
    }

    this.found = found;
    this.combobox.show(
      found.map((user) => ({ label: user.username, image: user.avatar, value: user })),
    );

    if (found.length === 0) {
      this.status.hidden = false;
      announce(NOTHING_FOUND);
    }
  }

  choose(user: FoundUser): void {
    this.controller?.abort();
    clearTimeout(this.timer);
    this.combobox.hide();
    this.input.value = user.username;
    this.show(user.username, user.avatar);
    this.changed();
    this.change.focus();
    announce(`${user.username} ausgewählt.`);
  }

  private scheduleLookup(): void {
    clearTimeout(this.timer);
    this.timer = setTimeout(() => void this.lookup(this.input.value.trim()), SEARCH_DELAY);
  }

  private keydown(event: KeyboardEvent): void {
    if (event.key !== "Enter" || event.isComposing) {
      return;
    }

    event.preventDefault();

    const name = this.input.value.trim().toLowerCase();
    const match = this.found.find((user) => user.username.toLowerCase() === name);

    if (match) {
      this.choose(match);
    }
  }

  private buildChosen(): void {
    const label = this.input.labels?.[0];

    if (label) {
      label.id ||= `user-selector-${selectors}-label`;
      this.chosen.setAttribute("aria-labelledby", label.id);
    }

    this.chosen.className = "cf-user-selector";
    this.chosen.setAttribute("role", "group");
    this.chosen.hidden = true;

    this.avatar.alt = "";
    this.avatar.width = 20;
    this.avatar.height = 20;
    this.avatar.className = "avatar";

    this.name.className = "cf-user-selector-name";

    const context = document.createElement("span");
    context.className = "visually-hidden";
    context.textContent = "Empfänger ";

    this.change.type = "button";
    this.change.className = "cf-btn";
    this.change.append(context, "ändern");
    this.change.addEventListener("click", () => this.edit());

    this.chosen.append(this.avatar, this.name, this.change);
  }

  private edit(): void {
    this.found = [];
    this.input.value = "";
    this.input.hidden = false;
    this.chosen.hidden = true;
    this.changed();
    this.input.focus();
    announce("Kein Empfänger ausgewählt.");
  }

  private show(username: string, avatar: string | null): void {
    this.avatar.hidden = !avatar;

    if (avatar) {
      this.avatar.src = avatar;
    }

    this.name.textContent = username;
    this.status.hidden = true;
    this.input.hidden = true;
    this.chosen.hidden = false;
  }

  private changed(): void {
    this.input.dispatchEvent(new Event("change", { bubbles: true }));
  }
}

export const setupUserSelectors = (root: ParentNode = document): UserSelector[] =>
  [...root.querySelectorAll<HTMLInputElement>(userSelectorInputSelector)].map(
    (input) =>
      new UserSelector(
        input,
        input.hasAttribute("data-user-selector-self") ? findWithSelf : findUsers,
      ),
  );
