// @vitest-environment happy-dom
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";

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

const PREVIEW_SETTLE = 2000;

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

const type = async (textarea: HTMLTextAreaElement, value: string): Promise<void> => {
  textarea.value = value;
  textarea.dispatchEvent(new Event("input"));
  await vi.advanceTimersByTimeAsync(0);
};

const textarea = (): HTMLTextAreaElement => document.querySelector("textarea")!;
const previewHtml = (): string =>
  document.querySelector(".cf-editor-preview .cf-posting-content")!.innerHTML;

describe("cf-editor preview", () => {
  let requests: string[];
  let pending: (() => void)[];
  let observed: ((entries: { isIntersecting: boolean }[]) => void) | undefined;

  const intersect = async (visible: boolean): Promise<void> => {
    observed?.([{ isIntersecting: visible }]);
    await vi.advanceTimersByTimeAsync(0);
  };

  const respond = async (): Promise<void> => {
    for (const release of pending.splice(0)) {
      release();
    }

    await vi.advanceTimersByTimeAsync(0);
  };

  beforeAll(async () => {
    await import("./preview");

    if (!customElements.get("cf-editor")) {
      customElements.define("cf-editor", CfEditor);
    }
  });

  beforeEach(async () => {
    requests = [];
    pending = [];

    vi.useFakeTimers();
    vi.stubGlobal(
      "IntersectionObserver",
      class {
        constructor(callback: (entries: { isIntersecting: boolean }[]) => void) {
          observed = callback;
        }

        observe(): void {}

        disconnect(): void {}
      },
    );
    vi.stubGlobal(
      "fetch",
      vi.fn((_url: string, init: RequestInit) => {
        const { content } = JSON.parse(String(init.body)) as { content: string };
        requests.push(content);

        return new Promise<Response>((resolve) => {
          pending.push(() => resolve(new Response(JSON.stringify({ html: `<p>${content}</p>` }))));
        });
      }),
    );

    setup('data-preview="posting"');
    await intersect(true);
    await vi.advanceTimersByTimeAsync(PREVIEW_SETTLE);
    await respond();
    requests = [];
  });

  afterEach(() => {
    vi.useRealTimers();
    vi.unstubAllGlobals();
  });

  it("sends a single follow-up for changes during a running request", async () => {
    await type(textarea(), "running 1");
    await vi.advanceTimersByTimeAsync(PREVIEW_SETTLE);
    await type(textarea(), "running 2");
    await vi.advanceTimersByTimeAsync(PREVIEW_SETTLE);
    await type(textarea(), "running 3");
    await vi.advanceTimersByTimeAsync(PREVIEW_SETTLE);

    expect(requests).toEqual(["running 1"]);

    await respond();
    await vi.advanceTimersByTimeAsync(PREVIEW_SETTLE);
    await respond();

    expect(requests).toEqual(["running 1", "running 3"]);
    expect(previewHtml()).toBe("<p>running 3</p>");
  });

  it("waits until the preview scrolls into view", async () => {
    await intersect(false);
    await type(textarea(), "hidden");
    await vi.advanceTimersByTimeAsync(PREVIEW_SETTLE);

    expect(requests).toEqual([]);

    await intersect(true);
    await respond();

    expect(requests).toEqual(["hidden"]);
    expect(previewHtml()).toBe("<p>hidden</p>");
  });

  it("keeps a minimum interval between requests", async () => {
    await type(textarea(), "interval 1");
    await vi.advanceTimersByTimeAsync(700);
    await respond();
    await type(textarea(), "interval 2");
    await vi.advanceTimersByTimeAsync(700);

    expect(requests).toEqual(["interval 1"]);

    await vi.advanceTimersByTimeAsync(800);

    expect(requests).toEqual(["interval 1", "interval 2"]);
  });

  it("serves earlier content from the cache", async () => {
    await type(textarea(), "cache 1");
    await vi.advanceTimersByTimeAsync(PREVIEW_SETTLE);
    await respond();
    await type(textarea(), "cache 2");
    await vi.advanceTimersByTimeAsync(PREVIEW_SETTLE);
    await respond();
    await type(textarea(), "cache 1");
    await vi.advanceTimersByTimeAsync(700);

    expect(requests).toEqual(["cache 1", "cache 2"]);
    expect(previewHtml()).toBe("<p>cache 1</p>");
  });
});
