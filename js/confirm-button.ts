import { announce } from "./announce";
import { confirmButtonSelector } from "./selectors";

const CONFIRM_DELAY = 500;

interface Armed {
  button: HTMLButtonElement;
  label: Element;
  nodes: ChildNode[];
  at: number;
}

let armed: Armed | null = null;

const disarm = (): void => {
  if (!armed) return;
  armed.label.replaceChildren(...armed.nodes);
  armed.button.removeAttribute("data-confirming");
  armed = null;
};

const addConfirmed = (form: HTMLFormElement): void => {
  if (form.querySelector('input[name="confirmed"]')) return;
  const confirmed = document.createElement("input");
  confirmed.type = "hidden";
  confirmed.name = "confirmed";
  confirmed.value = "1";
  confirmed.dataset.confirmed = "";
  form.append(confirmed);
};

const arm = (button: HTMLButtonElement): void => {
  const text = button.dataset.confirm || "Sind Sie sicher?";
  const label = button.querySelector("[data-confirm-label]") ?? button;
  armed = { button, label, nodes: [...label.childNodes], at: performance.now() };
  label.replaceChildren(text);
  button.setAttribute("data-confirming", "");
  announce(`${text} Zum Bestätigen erneut auslösen, Escape bricht ab.`);
};

export const setupConfirmButtons = (): void => {
  document.addEventListener("click", (event) => {
    const button =
      event.target instanceof Element
        ? event.target.closest<HTMLButtonElement>(confirmButtonSelector)
        : null;

    if (armed && button === armed.button) {
      if (performance.now() - armed.at < CONFIRM_DELAY) event.preventDefault();
      else if (button.form) addConfirmed(button.form);
      return;
    }

    disarm();
    if (!button) return;

    event.preventDefault();
    arm(button);
  });

  document.addEventListener("pointerdown", (event) => {
    if (armed && !(event.target instanceof Node && armed.button.contains(event.target))) {
      disarm();
    }
  });

  document.addEventListener("focusout", (event) => {
    if (armed && event.target === armed.button) disarm();
  });

  document.addEventListener("keydown", (event) => {
    if (event.key === "Escape" && armed) {
      disarm();
      announce("abgebrochen");
    }
  });

  window.addEventListener("pageshow", (event) => {
    if (!event.persisted) return;
    disarm();
    for (const confirmed of document.querySelectorAll("input[data-confirmed]")) confirmed.remove();
  });
};
