// @vitest-environment happy-dom
import { beforeAll, describe, expect, it } from "vitest";

import { CfEditor, imageProblem } from "./editor-element";
import { mentionNames } from "./suggestions";

const setup = (attributes = ""): HTMLTextAreaElement => {
  const template = document.createElement("template");
  template.innerHTML = `
    <form>
      <cf-editor data-min="3" data-max="10" ${attributes}>
        <div class="cf-cgroup">
          <label for="content">Text</label>
          <textarea id="content" name="content">Hallo</textarea>
        </div>
      </cf-editor>
    </form>`;
  document.body.replaceChildren(template.content);

  return document.querySelector("textarea")!;
};

const fileDrag = (type: string): Event =>
  Object.assign(new Event(type), { dataTransfer: { types: ["Files"] } });

describe("cf-editor", () => {
  beforeAll(() => {
    document.execCommand = () => false;
    customElements.define("cf-editor", CfEditor);
  });

  it("formats the selection with the toolbar", () => {
    const textarea = setup();
    textarea.setSelectionRange(0, 5);

    document.querySelector<HTMLButtonElement>("button[title^='Fett']")!.click();

    expect(textarea.value).toBe("**Hallo**");
  });

  it("shows the counter state", () => {
    const textarea = setup();
    const counter = document.querySelector<HTMLElement>(".cf-editor-counter")!;

    expect(counter.dataset.state).toBe("ok");

    textarea.value = "Hallo Welt!";
    textarea.dispatchEvent(new Event("input"));

    expect(counter.dataset.state).toBe("long");
  });

  it("offers image upload only with a limit", () => {
    setup();

    expect(document.querySelector("button[title='Bild']")).toBeNull();

    setup('data-upload-max="1024"');

    expect(document.querySelector("button[title='Bild']")).not.toBeNull();
    expect(document.querySelector(".cf-dropzone")).not.toBeNull();
  });

  it("watches file drags only while connected", () => {
    setup('data-upload-max="1024"');
    const editor = document.querySelector("cf-editor")!;
    const dropzone = document.querySelector(".cf-dropzone")!;

    editor.remove();
    window.dispatchEvent(fileDrag("dragenter"));

    expect(dropzone.classList.contains("dragging")).toBe(false);

    document.body.append(editor);
    window.dispatchEvent(fileDrag("dragenter"));

    expect(dropzone.classList.contains("dragging")).toBe(true);
  });
});

describe("image problems", () => {
  it("refuses other formats and too large files", () => {
    const png = new File(["x".repeat(10)], "a.png", { type: "image/png" });
    const pdf = new File(["x"], "a.pdf", { type: "application/pdf" });

    expect(imageProblem(png, 100)).toBeUndefined();
    expect(imageProblem(png, 5)).toMatch(/zu groß/);
    expect(imageProblem(pdf, 100)).toMatch(/kein Bild/);
  });
});

describe("mention names", () => {
  it("puts thread participants first without duplicates", () => {
    expect(mentionNames(["Rolf", "Alice"], ["Rolfi", "Rolf"], "rol")).toEqual(["Rolf", "Rolfi"]);
  });
});
