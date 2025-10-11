import { passwordInputSelector } from "./selectors";

const toggle = (input: HTMLInputElement, button: HTMLButtonElement, shown: boolean): void => {
  input.type = shown ? "text" : "password";
  button.textContent = shown ? "Passwort verbergen" : "Passwort anzeigen";
};

const enhance = (input: HTMLInputElement): void => {
  const button = document.createElement("button");
  button.type = "button";
  button.className = "cf-show-password";
  if (input.id) button.setAttribute("aria-controls", input.id);
  toggle(input, button, false);
  button.addEventListener("click", () => toggle(input, button, input.type === "password"));
  input.form?.addEventListener("submit", () => toggle(input, button, false));
  input.after(button);
};

export const setupShowPassword = (): void => {
  document.querySelectorAll<HTMLInputElement>(passwordInputSelector).forEach(enhance);
};
