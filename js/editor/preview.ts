import { highlight } from "../posting-content/highlight";
import { updateScrollable } from "../posting-content/scrollables";
import { scrollableSelector } from "../posting-content/selectors";
import { postJson } from "../utils";

export type PreviewKind = "posting" | "mail";

const enhance = async (root: HTMLElement): Promise<void> => {
  if (root.querySelector("code.math-source")) {
    const { renderFormulas } = await import("../posting-content/math");
    renderFormulas(root.parentElement ?? root);
  }

  await highlight(root.parentElement ?? root);

  for (const element of root.querySelectorAll<HTMLElement>(scrollableSelector)) {
    updateScrollable(element);
  }
};

export const renderPreview = async (
  target: HTMLElement,
  content: string,
  kind: PreviewKind,
  signal: AbortSignal,
): Promise<void> => {
  const result = await postJson<{ html: string }>("/api/preview", { content, kind }, signal);

  if (signal.aborted) {
    return;
  }

  if (!result.ok) {
    target.textContent = "Die Vorschau konnte nicht erstellt werden.";
    return;
  }

  target.innerHTML = result.value.html;
  await enhance(target);
};
