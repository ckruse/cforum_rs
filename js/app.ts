import { setupAlerts } from "./alerts";
import { settleDrafts } from "./drafts";
import { highlightSelector, mathSelector, scrollableSelector } from "./posting-content/selectors";

document.documentElement.classList.add("js");
settleDrafts();
setupAlerts();

if (document.querySelector("[data-tags-cloud]")) {
  void import("./tags-cloud").then(({ enhanceTagsCloud }) => enhanceTagsCloud());
}

if (document.querySelector('input[data-user-selector="single"]')) {
  void import("./user-selector").then(({ setupUserSelectors }) => setupUserSelectors());
}

if (document.querySelector("cf-editor, cf-posting-form, cf-tag-input, a[data-inline-answer]")) {
  void import("./editor/index");
}

if (document.querySelector("form[data-validate]")) {
  void import("./form-validation").then(({ setupValidation }) => {
    for (const form of document.querySelectorAll<HTMLFormElement>("form[data-validate]")) {
      setupValidation(form);
    }
  });
}

if (document.querySelector("button[data-confirm]")) {
  void import("./confirm-button").then(({ setupConfirmButtons }) => setupConfirmButtons());
}

if (document.querySelector("form[data-cite-form], .cf-cite .cf-voting-area")) {
  void import("./cites").then(({ setupCiteForm, setupCiteVoting }) => {
    setupCiteForm();
    setupCiteVoting();
  });
}

if (document.querySelector("form[data-flag-form]")) {
  void import("./flag").then(({ setupFlagForm }) => setupFlagForm());
}

if (document.querySelector('input[type="password"]')) {
  void import("./show-password").then(({ setupShowPassword }) => setupShowPassword());
}

if (document.querySelector(".cf-activity-chart")) {
  void import("./activity-chart")
    .then(({ setupActivityChart }) => setupActivityChart())
    .catch((error: unknown) => console.error("activity chart:", error));
}

const enhancements: Promise<void>[] = [];

if (document.querySelector(highlightSelector)) {
  enhancements.push(import("./posting-content/highlight").then(({ highlight }) => highlight()));
}

if (document.querySelector(mathSelector)) {
  enhancements.push(
    import("./posting-content/math").then(({ renderFormulas }) => renderFormulas()),
  );
}

if (enhancements.length > 0 || document.querySelector(scrollableSelector)) {
  void Promise.allSettled(enhancements)
    .then(() => import("./posting-content/scrollables"))
    .then(({ watchScrollables }) => watchScrollables());
}
