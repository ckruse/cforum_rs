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

export const setupAlerts = (): void => {
  for (const alert of document.querySelectorAll(".cf-alert")) {
    addCloseButton(alert);

    if (alert.classList.contains("cf-success")) {
      setTimeout(() => dismiss(alert), SUCCESS_TIMEOUT);
    }
  }

  document.addEventListener("click", (event) => {
    if (!(event.target instanceof Element)) return;

    const alert =
      event.target.closest(".cf-alert .close")?.closest(".cf-alert") ??
      event.target.closest("#alerts-container .cf-alert");

    if (alert) dismiss(alert);
  });
};
