// @vitest-environment happy-dom
import { beforeEach, describe, expect, it } from "vitest";

import { setupShowPassword } from "./show-password";

const input = (): HTMLInputElement => document.querySelector("input") as HTMLInputElement;
const button = (): HTMLButtonElement =>
  document.querySelector(".cf-show-password") as HTMLButtonElement;

describe("setupShowPassword", () => {
  beforeEach(() => {
    document.body.innerHTML = '<form><input id="pw" type="password"></form>';
    setupShowPassword();
  });

  it("toggles the field", () => {
    expect(button().getAttribute("aria-controls")).toBe("pw");
    expect(button().textContent).toBe("Passwort anzeigen");

    button().click();
    expect(input().type).toBe("text");
    expect(button().textContent).toBe("Passwort verbergen");

    button().click();
    expect(input().type).toBe("password");
  });

  it("hides the value again on submit", () => {
    button().click();
    document.querySelector("form")?.dispatchEvent(new Event("submit"));
    expect(input().type).toBe("password");
    expect(button().textContent).toBe("Passwort anzeigen");
  });
});
