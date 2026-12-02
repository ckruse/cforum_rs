export const setPressed = (button: Element | null | undefined, pressed: boolean): void => {
  if (!(button instanceof HTMLElement)) return;

  button.setAttribute("aria-pressed", String(pressed));

  const title = pressed ? button.dataset.pressedTitle : button.dataset.title;
  if (title) button.title = title;
};
