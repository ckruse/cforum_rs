// @vitest-environment happy-dom
import { beforeAll, describe, expect, it, vi } from "vitest";

import { setupValidation } from "../form-validation";
import { CfTagInput } from "./tag-input-element";

describe("cf-tag-input", () => {
  beforeAll(() => {
    vi.stubGlobal(
      "fetch",
      vi.fn(() =>
        Promise.resolve(new Response("[]", { headers: { "content-type": "application/json" } })),
      ),
    );
    customElements.define("cf-tag-input", CfTagInput);
  });

  it("clears the validation error as soon as a tag is added", () => {
    const template = document.createElement("template");
    template.innerHTML = `
      <form>
        <cf-tag-input data-min="1" data-max="3">
          <fieldset>
            <legend>Tags</legend>
            <ul class="cf-form-tagslist">
              <li class="cf-cgroup"><label for="tags-1">Tag 1</label><input id="tags-1" name="tags" value=""></li>
            </ul>
          </fieldset>
        </cf-tag-input>
      </form>`;
    document.body.replaceChildren(template.content);
    setupValidation(document.querySelector("form")!);

    const input = document.querySelector<HTMLInputElement>("#tags-new")!;
    input.dispatchEvent(new Event("invalid", { cancelable: true }));

    expect(input.getAttribute("aria-invalid")).toBe("true");

    input.value = "html";
    input.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", cancelable: true }));

    expect(input.hasAttribute("aria-invalid")).toBe(false);
  });
});
