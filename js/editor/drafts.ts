type Fields = Record<string, string | string[] | boolean>;

export interface Draft {
  fields: Fields;
  savedAt: number;
}

export const DRAFT_PREFIX = "cf-draft:";
const MAX_AGE = 30 * 24 * 60 * 60 * 1000;
const SKIPPED = new Set(["preview", "website"]);

type Field = HTMLInputElement | HTMLTextAreaElement | HTMLSelectElement;

const isField = (element: Element): element is Field =>
  element instanceof HTMLInputElement ||
  element instanceof HTMLTextAreaElement ||
  element instanceof HTMLSelectElement;

const isValid = (draft: unknown): draft is Draft => {
  if (typeof draft !== "object" || draft === null) {
    return false;
  }

  const { fields, savedAt } = draft as Partial<Draft>;
  return (
    typeof savedAt === "number" &&
    typeof fields === "object" &&
    fields !== null &&
    !Array.isArray(fields)
  );
};

export const readDraft = (storage: Storage, key: string, now = Date.now()): Draft | null => {
  try {
    const raw = storage.getItem(DRAFT_PREFIX + key);

    if (!raw) {
      return null;
    }

    const draft = JSON.parse(raw) as Draft;

    if (!isValid(draft) || now - draft.savedAt > MAX_AGE) {
      storage.removeItem(DRAFT_PREFIX + key);
      return null;
    }

    return draft;
  } catch {
    return null;
  }
};

export const writeDraft = (
  storage: Storage,
  key: string,
  fields: Fields,
  now = Date.now(),
): void => {
  try {
    storage.setItem(DRAFT_PREFIX + key, JSON.stringify({ fields, savedAt: now }));
  } catch {
    return;
  }
};

export const removeDraft = (storage: Storage, key: string): void => {
  try {
    storage.removeItem(DRAFT_PREFIX + key);
  } catch {
    return;
  }
};

export const collectFields = (form: HTMLFormElement): Fields => {
  const fields: Fields = {};

  for (const element of form.elements) {
    if (!isField(element)) {
      continue;
    }

    const name = element.name;

    if (!name || SKIPPED.has(name) || element.disabled) {
      continue;
    }

    if (element instanceof HTMLInputElement && element.type === "file") {
      continue;
    }

    if (element instanceof HTMLInputElement && element.type === "checkbox") {
      fields[name] = element.checked;
    } else if (name === "tags") {
      const tags = (fields[name] as string[] | undefined) ?? [];

      if (element.value.trim()) {
        tags.push(element.value.trim());
      }

      fields[name] = tags;
    } else {
      fields[name] = element.value;
    }
  }

  return fields;
};

export const differs = (draft: Fields, current: Fields): boolean =>
  Object.entries(draft).some(
    ([name, value]) =>
      JSON.stringify(value) !== JSON.stringify(current[name] ?? (Array.isArray(value) ? [] : "")),
  );

export const restoreFields = (form: HTMLFormElement, fields: Fields): string[] => {
  for (const [name, value] of Object.entries(fields)) {
    if (name === "tags") {
      continue;
    }

    const element = form.elements.namedItem(name);

    if (element instanceof HTMLInputElement && element.type === "checkbox") {
      element.checked = value === true;
    } else if (element instanceof Element && isField(element)) {
      element.value = String(value);
    }
  }

  const tags = fields.tags;
  return Array.isArray(tags) ? tags : [];
};
