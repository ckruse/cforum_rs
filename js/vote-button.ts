import { suppressPreview } from "./utils";

export const setPressed = (button: Element | null | undefined, pressed: boolean): void => {
  if (!(button instanceof HTMLElement)) return;

  button.setAttribute("aria-pressed", String(pressed));
  suppressPreview(button);

  const title = pressed ? button.dataset.pressedTitle : button.dataset.title;
  if (title) button.title = title;

  const withdraw =
    button instanceof HTMLButtonElement ? button.form?.elements.namedItem("withdraw") : null;
  if (withdraw instanceof HTMLInputElement) withdraw.value = pressed ? "yes" : "no";
};
