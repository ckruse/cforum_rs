import "temml/dist/Temml-Local.css";
import temml from "temml";

import { mathSelector } from "../selectors";

export const renderFormulas = (root: ParentNode = document): void => {
  for (const element of root.querySelectorAll<HTMLElement>(mathSelector)) {
    const tex = (element.textContent ?? "").replace(/^\$\$/, "").replace(/\$\$$/, "");
    const display = element.classList.contains("math-display");
    const formula = document.createElement("span");

    formula.className = "formula";

    if (display) {
      formula.classList.add("formula-display");
      formula.tabIndex = 0;
      formula.setAttribute("role", "region");
      formula.setAttribute("aria-label", "Formel");
    }

    formula.innerHTML = temml.renderToString(tex, {
      displayMode: display,
      throwOnError: false,
      annotate: display,
      wrap: "tex",
    });

    element.replaceWith(formula);
  }
};
