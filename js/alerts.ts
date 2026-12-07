import { announce } from "./announce";

const FADE_DURATION = 300;

const dismiss = (alert: Element): void => {
  if (alert.contains(document.activeElement)) {
    const closeButtons = document.querySelectorAll<HTMLElement>(".cf-alert:not(.dismissed) .close");
    const next = [...closeButtons].find((button) => !alert.contains(button));
    (next ?? document.getElementById("main-content"))?.focus();
  }

  alert.classList.add("dismissed");
  setTimeout(() => alert.remove(), FADE_DURATION);
};

const dismissTransient = (except?: EventTarget | null): void => {
  for (const alert of document.querySelectorAll(".cf-alert[data-transient]:not(.dismissed)")) {
    if (except instanceof Node && alert.contains(except)) continue;

    dismiss(alert);
  }
};

const addCloseButton = (alert: Element): void => {
  const button = document.createElement("button");
  button.type = "button";
  button.className = "close";
  button.setAttribute("aria-label", "schließen");
  alert.prepend(button);
};

export const showNotice = (message: string, href: string): HTMLElement => {
  const alert = document.createElement("div");
  alert.className = "cf-success cf-alert";

  const link = document.createElement("a");
  link.href = href;
  link.textContent = message;
  alert.append(link);

  addCloseButton(alert);
  dismissTransient();
  document.getElementById("alerts-container")?.append(alert);
  announce(message);

  return alert;
};

export const setupAlerts = (): void => {
  for (const alert of document.querySelectorAll(".cf-alert")) {
    addCloseButton(alert);
  }

  for (const alert of document.querySelectorAll<HTMLElement>("#alerts-container .cf-success")) {
    alert.dataset.transient = "";
  }

  document.addEventListener("pointerdown", (event) => dismissTransient(event.target), true);
  document.addEventListener("keydown", (event) => dismissTransient(event.target), true);

  document.addEventListener("click", (event) => {
    if (!(event.target instanceof Element)) return;

    const alert =
      event.target.closest(".cf-alert .close")?.closest(".cf-alert") ??
      event.target.closest("#alerts-container .cf-alert");

    if (alert) dismiss(alert);
  });
};
