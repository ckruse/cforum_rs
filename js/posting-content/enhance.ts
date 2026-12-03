import { scrollableSelector } from "../selectors";
import { highlight } from "./highlight";
import { updateScrollable } from "./scrollables";

export const enhance = async (root: HTMLElement): Promise<void> => {
  if (root.querySelector("code.math-source")) {
    const { renderFormulas } = await import("./math");
    renderFormulas(root);
  }

  await highlight(root);

  for (const element of root.querySelectorAll<HTMLElement>(scrollableSelector)) {
    updateScrollable(element);
  }
};
