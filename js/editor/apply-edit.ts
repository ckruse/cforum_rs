import type { Edit } from "./text-ops";

export const applyEdit = (field: HTMLInputElement | HTMLTextAreaElement, next: Edit): void => {
  const old = field.value;
  const longest = Math.min(old.length, next.value.length);
  let prefix = 0;

  while (prefix < longest && old[prefix] === next.value[prefix]) {
    prefix++;
  }

  let suffix = 0;

  while (suffix < longest - prefix && old.at(-1 - suffix) === next.value.at(-1 - suffix)) {
    suffix++;
  }

  const replacement = next.value.slice(prefix, next.value.length - suffix);

  field.focus();
  field.setSelectionRange(prefix, old.length - suffix);

  const done =
    replacement === ""
      ? prefix === old.length - suffix || document.execCommand("delete")
      : document.execCommand("insertText", false, replacement);

  if (!done || field.value !== next.value) {
    field.value = next.value;
    field.dispatchEvent(new Event("input", { bubbles: true }));
  }

  field.setSelectionRange(next.start, next.end);
};
