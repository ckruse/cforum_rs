// @vitest-environment happy-dom
import { beforeAll, describe, expect, it } from "vitest";

import { CfPostingForm } from "./posting-form-element";

describe("cf-posting-form", () => {
  beforeAll(() => {
    customElements.define("cf-posting-form", CfPostingForm);
  });

  it("applies the limits of the chosen forum", () => {
    const template = document.createElement("template");
    template.innerHTML = `
      <cf-posting-form data-draft-key="/all/new">
        <form>
          <select name="forum_id">
            <option value="" data-min-length="5" data-max-length="20000" data-min-tags="0" data-max-tags="5">Bitte wählen</option>
            <option value="1" data-min-length="10" data-max-length="500" data-min-tags="1" data-max-tags="2">Self</option>
          </select>
          <cf-editor data-min="5" data-max="20000" data-upload-max="4096"><textarea name="content"></textarea></cf-editor>
          <cf-tag-input data-min="0" data-max="5"></cf-tag-input>
        </form>
      </cf-posting-form>`;
    document.body.replaceChildren(template.content);

    const select = document.querySelector("select")!;
    select.value = "1";
    select.dispatchEvent(new Event("change"));

    const editor = document.querySelector<HTMLElement>("cf-editor")!;
    const tags = document.querySelector<HTMLElement>("cf-tag-input")!;

    expect({ ...editor.dataset }).toEqual({ min: "10", max: "500", uploadMax: "4096" });
    expect({ ...tags.dataset }).toEqual({ min: "1", max: "2" });
  });

  it("does not count a prefilled quote as a change", async () => {
    const template = document.createElement("template");
    template.innerHTML = `
      <cf-posting-form data-draft-key="/self/new">
        <form><textarea name="content">> alt</textarea></form>
      </cf-posting-form>`;
    document.body.replaceChildren(template.content);
    await Promise.resolve();

    const form = document.querySelector<CfPostingForm>("cf-posting-form")!;
    form.prefill("> Zitat");

    expect(document.querySelector("textarea")!.value).toBe("> Zitat");
    expect(form.changed).toBe(false);
  });
});
