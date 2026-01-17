import { announce } from "./announce";

const SUCCESS_TIMEOUT = 5000;
const FADE_DURATION = 300;

const dismiss = (alert: Element): void => {
  alert.classList.add("dismissed");
  setTimeout(() => alert.remove(), FADE_DURATION);
};

const addCloseButton = (alert: Element): void => {
  const button = document.createElement("button");
  button.type = "button";
  button.className = "close";
  button.setAttribute("aria-label", "schließen");
  alert.prepend(button);
};

const enhance = (alert: Element): void => {
  addCloseButton(alert);

  if (alert.classList.contains("cf-success")) {
    setTimeout(() => dismiss(alert), SUCCESS_TIMEOUT);
  }
};

export const showSuccess = (message: string): void => {
  const alert = document.createElement("div");
  alert.className = "cf-success cf-alert";
  alert.textContent = message;

  enhance(alert);
  document.getElementById("alerts-container")?.append(alert);
  announce(message);
};

export const showNotice = (message: string, href: string): HTMLElement => {
  const alert = document.createElement("div");
  alert.className = "cf-success cf-alert";

  const link = document.createElement("a");
  link.href = href;
  link.textContent = message;
  alert.append(link);

  addCloseButton(alert);
  document.getElementById("alerts-container")?.append(alert);
  announce(message);

  return alert;
};

export const setupAlerts = (): void => {
  for (const alert of document.querySelectorAll(".cf-alert")) {
    enhance(alert);
  }

  document.addEventListener("click", (event) => {
    if (!(event.target instanceof Element)) return;

    const alert =
      event.target.closest(".cf-alert .close")?.closest(".cf-alert") ??
      event.target.closest("#alerts-container .cf-alert");

    if (alert) dismiss(alert);
  });
};
