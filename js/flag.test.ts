// @vitest-environment happy-dom
import { beforeEach, describe, expect, it } from "vitest";

import { setupFlagForm } from "./flag";

const urlField = (): HTMLInputElement => document.querySelector('[name="duplicate_url"]')!;
const customField = (): HTMLTextAreaElement => document.querySelector('[name="custom_reason"]')!;
const groupOf = (field: HTMLElement): HTMLElement => field.closest(".cf-cgroup")!;

const choose = (reason: string): void => {
  document.querySelector<HTMLInputElement>(`input[name="reason"][value="${reason}"]`)!.click();
};

describe("flag form", () => {
  beforeEach(() => {
    document.body.innerHTML = `
      <form data-flag-form>
        <fieldset class="cf-cgroup">
          <input type="radio" name="reason" value="spam">
          <input type="radio" name="reason" value="duplicate">
          <input type="radio" name="reason" value="custom">
        </fieldset>
        <div class="cf-cgroup"><input type="url" name="duplicate_url"></div>
        <div class="cf-cgroup"><textarea name="custom_reason"></textarea></div>
      </form>`;
    setupFlagForm();
  });

  it("hides both fields while no reason needs them", () => {
    expect(groupOf(urlField()).hidden).toBe(true);
    expect(groupOf(customField()).hidden).toBe(true);
    expect(urlField().required).toBe(false);
    expect(customField().required).toBe(false);
  });

  it("shows and requires only the field of the chosen reason", () => {
    choose("duplicate");

    expect(groupOf(urlField()).hidden).toBe(false);
    expect(urlField().required).toBe(true);
    expect(groupOf(customField()).hidden).toBe(true);

    choose("custom");

    expect(groupOf(customField()).hidden).toBe(false);
    expect(customField().required).toBe(true);
    expect(groupOf(urlField()).hidden).toBe(true);
    expect(urlField().required).toBe(false);
  });
});
