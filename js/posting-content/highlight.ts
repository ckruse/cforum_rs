import { aliases, load } from "virtual:prism-languages";

import { highlightSelector } from "../selectors";

const components = import.meta.glob([
  "/node_modules/prismjs/components/prism-*.js",
  "!/node_modules/prismjs/components/prism-*.min.js",
  "!/node_modules/prismjs/components/prism-core.js",
]);

const ownAliases: Record<string, string> = { html: "markup", "c++": "cpp", js: "javascript" };

export const languageOf = (element: Element): string | null => {
  for (const name of element.classList) {
    if (name.startsWith("language-")) {
      const written = name.slice("language-".length).toLowerCase().replace(/,$/, "");
      const language = ownAliases[written] ?? aliases[written] ?? written;
      return language in load ? language : null;
    }
  }

  return null;
};

type PrismGlobal = { Prism?: { manual?: boolean } };

export const highlight = async (root: ParentNode = document): Promise<void> => {
  const elements = [...root.querySelectorAll<HTMLElement>(highlightSelector)].flatMap((element) => {
    const language = languageOf(element);
    return language ? [{ element, language }] : [];
  });

  if (elements.length === 0) {
    return;
  }

  (globalThis as PrismGlobal).Prism ??= { manual: true };
  const { default: Prism } = await import("prismjs");

  for (const language of new Set(elements.map((e) => e.language))) {
    for (const component of load[language] ?? []) {
      if (!Prism.languages[component]) {
        await components[`/node_modules/prismjs/components/prism-${component}.js`]?.();
      }
    }
  }

  for (const { element, language } of elements) {
    const grammar = Prism.languages[language];
    if (grammar) {
      element.innerHTML = Prism.highlight(element.textContent ?? "", grammar, language);
    }
  }
};
