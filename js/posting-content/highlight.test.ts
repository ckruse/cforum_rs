// @vitest-environment happy-dom
import { describe, expect, it } from "vitest";

import { highlight, languageOf } from "./highlight";

const code = (className: string, text = ""): HTMLElement => {
  const element = document.createElement("code");
  element.className = className;
  element.textContent = text;
  return element;
};

const posting = (html: string): HTMLElement => {
  const element = document.createElement("div");
  element.className = "cf-posting-content";
  element.innerHTML = html;
  return element;
};

describe("languageOf", () => {
  it("resolves cfmarkdown's and Prism's aliases", () => {
    expect(languageOf(code("block language-html"))).toBe("markup");
    expect(languageOf(code("block language-c++"))).toBe("cpp");
    expect(languageOf(code("block language-JS"))).toBe("javascript");
    expect(languageOf(code("block language-py"))).toBe("python");
  });

  it("ignores a trailing comma", () => {
    expect(languageOf(code("block language-php,"))).toBe("php");
  });

  it("knows only Prism's languages", () => {
    expect(languageOf(code("block language-klingon"))).toBeNull();
    expect(languageOf(code("block"))).toBeNull();
  });
});

describe("highlight", () => {
  it("highlights with the language components loaded on demand", async () => {
    const root = posting(
      '<pre><code class="block language-php">&lt;?php echo $a; ?&gt;</code></pre><code class="language-css">a { color: red }</code>',
    );

    await highlight(root);

    expect(root.querySelector(".language-php")?.innerHTML).toContain(
      '<span class="token keyword">echo</span>',
    );
    expect(root.querySelector(".language-php")?.textContent).toBe("<?php echo $a; ?>");
    expect(root.querySelector(".language-css")?.innerHTML).toContain(
      '<span class="token property">color</span>',
    );
  });

  it("leaves unknown languages alone", async () => {
    const root = posting('<code class="language-klingon">&lt;b&gt;</code>');

    await highlight(root);

    expect(root.innerHTML).toBe('<code class="language-klingon">&lt;b&gt;</code>');
  });
});
