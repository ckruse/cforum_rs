// @vitest-environment happy-dom
import { beforeEach, describe, expect, it } from "vitest";

import { setupValidation } from "./form-validation";

const form = (): HTMLFormElement => document.querySelector("form") as HTMLFormElement;
const subject = (): HTMLInputElement => document.querySelector("#subject") as HTMLInputElement;
const error = (): HTMLElement | null => document.querySelector("label .cf-field-error");

describe("setupValidation", () => {
  beforeEach(() => {
    document.body.innerHTML = `
      <form>
        <div class="cf-cgroup">
          <label for="subject">Betreff</label>
          <input id="subject" name="subject" required>
        </div>
        <button type="submit">speichern</button>
      </form>`;
    setupValidation(form());
  });

  it("shows the error at the label and focuses the field", () => {
    const event = new Event("invalid", { cancelable: true });
    subject().dispatchEvent(event);

    expect(event.defaultPrevented).toBe(true);
    expect(error()?.textContent).toBe("darf nicht leer sein");
    expect(subject().getAttribute("aria-invalid")).toBe("true");
    expect(subject().getAttribute("aria-describedby")).toBe("subject-errors");
    expect(subject().closest(".cf-cgroup")?.classList.contains("has-error")).toBe(true);
    expect(document.activeElement).toBe(subject());
  });

  it("clears the error once the field is valid", () => {
    subject().dispatchEvent(new Event("invalid", { cancelable: true }));
    subject().value = "Hallo";
    subject().dispatchEvent(new Event("input", { bubbles: true }));

    expect(error()).toBeNull();
    expect(subject().hasAttribute("aria-invalid")).toBe(false);
    expect(subject().hasAttribute("aria-describedby")).toBe(false);
  });
});
