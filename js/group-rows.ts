import { announce } from "./announce";
import {
  groupAddRowSelector,
  groupMemberSearchSelector,
  groupRemoveRowSelector,
} from "./selectors";

const ADDED: Record<string, string> = {
  permissions: "Zeile für ein weiteres Forenrecht hinzugefügt.",
};

const REMOVED: Record<string, string> = {
  members: "Mitglied entfernt.",
  permissions: "Forenrecht entfernt.",
};

const counters = new WeakMap<HTMLElement, number>();

const nextIndex = (list: HTMLElement): number => {
  const index = (counters.get(list) ?? list.children.length) + 1;
  counters.set(list, index);

  return index;
};

export const updateEmpty = (list: HTMLElement): void => {
  const hint = list.closest("fieldset")?.querySelector<HTMLElement>("[data-group-rows-empty]");

  if (hint) {
    hint.hidden = list.children.length > 0;
  }
};

export const addRow = (button: HTMLButtonElement): HTMLElement | null => {
  const kind = button.dataset.groupAddRow ?? "";
  const fieldset = button.closest("fieldset");
  const list = fieldset?.querySelector<HTMLElement>(`[data-group-rows="${kind}"]`);
  const template = fieldset?.querySelector<HTMLTemplateElement>(
    `template[data-group-row-template="${kind}"]`,
  );

  if (!list || !template) {
    return null;
  }

  const holder = document.createElement("ul");
  holder.innerHTML = template.innerHTML.replaceAll("__index__", String(nextIndex(list)));

  const row = holder.firstElementChild;

  if (!(row instanceof HTMLElement)) {
    return null;
  }

  list.append(row);
  updateEmpty(list);

  row.querySelector<HTMLElement>("input, select")?.focus();
  announce(ADDED[kind] ?? "");

  return row;
};

export const removeRow = (button: HTMLButtonElement): void => {
  const kind = button.dataset.groupRemoveRow ?? "";
  const row = button.closest("li");
  const list = row?.parentElement;

  if (!row || !list) {
    return;
  }

  const sibling = row.nextElementSibling ?? row.previousElementSibling;
  const fieldset = list.closest("fieldset");

  row.remove();
  updateEmpty(list);

  const target =
    sibling?.querySelector<HTMLElement>(groupRemoveRowSelector) ??
    fieldset?.querySelector<HTMLElement>(`${groupAddRowSelector}, ${groupMemberSearchSelector}`);

  target?.focus();
  announce(REMOVED[kind] ?? "");
};

export const setupGroupRows = (root: HTMLElement = document.body): void => {
  for (const button of root.querySelectorAll<HTMLButtonElement>(groupAddRowSelector)) {
    button.addEventListener("click", () => addRow(button));
  }

  root.addEventListener("click", (event) => {
    const button = (event.target as Element).closest<HTMLButtonElement>(groupRemoveRowSelector);

    if (button && root.contains(button)) {
      removeRow(button);
    }
  });
};
