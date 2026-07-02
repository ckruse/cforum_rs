import { announce } from "./announce";
import { Combobox } from "./combobox";
import { updateEmpty } from "./group-rows";
import { groupMemberSearchSelector } from "./selectors";
import { type FindUsers, type FoundUser, findUsers } from "./user-selector";

const SEARCH_DELAY = 300;
const NOTHING_FOUND = "Keine Benutzer gefunden.";

const findWithSelf: FindUsers = (term, signal) => findUsers(term, signal, true);

export class GroupMembers {
  private readonly combobox: Combobox<FoundUser>;
  private controller: AbortController | undefined;
  private timer: ReturnType<typeof setTimeout> | undefined;

  constructor(
    private readonly input: HTMLInputElement,
    private readonly find: FindUsers = findWithSelf,
  ) {
    this.combobox = new Combobox<FoundUser>(input, "Gefundene Benutzer", (option) =>
      this.add(option.value),
    );

    input.parentElement?.classList.add("cf-user-selector-field");
    input.after(this.combobox.list);

    input.addEventListener("input", () => this.scheduleLookup());
    input.addEventListener("keydown", (event) => {
      if (event.key === "Enter" && !event.isComposing) {
        event.preventDefault();
      }
    });
  }

  private get list(): HTMLElement | null {
    return (
      this.input.closest("fieldset")?.querySelector<HTMLElement>('[data-group-rows="members"]') ??
      null
    );
  }

  private get template(): HTMLTemplateElement | null {
    return (
      this.input
        .closest("fieldset")
        ?.querySelector<HTMLTemplateElement>('template[data-group-row-template="members"]') ?? null
    );
  }

  private memberIds(): number[] {
    return [...(this.list?.querySelectorAll<HTMLInputElement>('input[name="user_ids"]') ?? [])].map(
      (input) => Number(input.value),
    );
  }

  async lookup(term: string): Promise<void> {
    this.controller?.abort();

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

    const members = this.memberIds();
    const candidates = found.filter((user) => !members.includes(user.user_id));

    this.combobox.show(
      candidates.map((user) => ({ label: user.username, image: user.avatar, value: user })),
    );

    if (candidates.length === 0) {
      announce(NOTHING_FOUND);
    }
  }

  add(user: FoundUser): HTMLLIElement | null {
    this.controller?.abort();
    clearTimeout(this.timer);

    const list = this.list;
    const row = this.template?.content.firstElementChild?.cloneNode(true);

    if (!list || !(row instanceof HTMLLIElement)) {
      return null;
    }

    if (this.memberIds().includes(user.user_id)) {
      announce(`${user.username} ist bereits Mitglied.`);
      return null;
    }

    row.dataset.username = user.username;

    const avatar = row.querySelector<HTMLImageElement>("img.avatar");

    if (user.avatar) {
      avatar?.setAttribute("src", user.avatar);
    } else {
      avatar?.remove();
    }

    for (const label of row.querySelectorAll(
      ".cf-admin-group-member-name, [data-group-member-label]",
    )) {
      label.textContent = user.username;
    }

    const field = row.querySelector<HTMLInputElement>('input[name="user_ids"]');

    if (field) {
      field.value = String(user.user_id);
    }

    const before = [...list.querySelectorAll<HTMLLIElement>(":scope > li")].find(
      (item) =>
        (item.dataset.username ?? "").localeCompare(user.username, "de", { sensitivity: "base" }) >
        0,
    );

    list.insertBefore(row, before ?? null);
    updateEmpty(list);

    this.input.value = "";
    this.input.focus();
    announce(`${user.username} hinzugefügt.`);

    return row;
  }

  private scheduleLookup(): void {
    clearTimeout(this.timer);
    this.timer = setTimeout(() => void this.lookup(this.input.value.trim()), SEARCH_DELAY);
  }
}

export const setupGroupMembers = (root: ParentNode = document): GroupMembers[] =>
  [...root.querySelectorAll<HTMLInputElement>(groupMemberSearchSelector)].map(
    (input) => new GroupMembers(input),
  );
