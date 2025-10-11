import "temml/dist/Temml-Local.css";
import temml from "temml";

import { mathSelector } from "../selectors";

export const renderFormulas = (root: ParentNode = document): void => {
  for (const element of root.querySelectorAll<HTMLElement>(mathSelector)) {
    const tex = (element.textContent ?? "").replace(/^\$\$/, "").replace(/\$\$$/, "");
    const formula = document.createElement("span");

    formula.className = "formula";
    formula.tabIndex = 0;
    formula.setAttribute("role", "region");
    formula.setAttribute("aria-label", "Formel");
    formula.innerHTML = temml.renderToString(tex, {
      displayMode: true,
      throwOnError: false,
      annotate: true,
    });

    element.replaceWith(formula);
  }
};
