import { highlightSelector, mathSelector, scrollableSelector } from "./posting-content/selectors";

document.documentElement.classList.add("js");

if (document.querySelector("[data-tags-cloud]")) {
  void import("./tags-cloud").then(({ enhanceTagsCloud }) => enhanceTagsCloud());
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
