// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from "vitest";

import { watchAnswers } from "./answers";
import { FakeSocket } from "./test-socket";

vi.stubGlobal("WebSocket", FakeSocket);

const header = (id: number, subject?: string): string => `
  <div class="cf-message-header" id="m${id}">
    <a class="message-link" href="/m${id}">
      ${subject ? `<span class="subject">${subject}</span>` : ""}
      <span class="details"><span class="author">Autor ${id}</span></span>
    </a>
  </div>`;

const entry = `
  <article class="cf-thread threadlist" id="t1">
    <header class="cf-message-header first" id="m10">
      <a class="message-link" href="/m10"><span class="subject">Wurzel</span><span class="author">Autor 10</span></a>
    </header>
    <ol>
      <li class="cf-message-answers">
        ${header(11, "Geändert")}
        <ol>
          <li class="cf-message-answers">
            ${header(12)}
            <ol><li class="cf-message-answers">${header(13)}</li></ol>
          </li>
        </ol>
      </li>
      <li class="cf-message-answers">${header(14)}</li>
    </ol>
  </article>`;

const alerts = (): [string, string][] =>
  [...document.querySelectorAll<HTMLAnchorElement>("#alerts-container .cf-alert a")].map((link) => [
    link.textContent ?? "",
    new URL(link.href).pathname,
  ]);

const settle = () => new Promise((resolve) => setTimeout(resolve, 0));

describe("live answers", () => {
  afterEach(() => vi.restoreAllMocks());

  it("shows one alert for the latest answer with its inherited subject", async () => {
    document.body.innerHTML = `
      <div id="alerts-container"></div>
      <cf-posting-form data-thread-id="1" data-live-entry="/all/threads/1/entry"></cf-posting-form>`;

    const fetch = vi
      .spyOn(globalThis, "fetch")
      .mockImplementation(() => Promise.resolve(new Response(entry)));
    watchAnswers(document.querySelector<HTMLElement>("cf-posting-form")!);

    const socket = FakeSocket.latest();
    socket.open();

    const receive = async (messageId: number): Promise<void> => {
      socket.receive({
        type: "message:new",
        topic: "thread:1",
        thread_id: 1,
        message_id: messageId,
      });
      await settle();
      await settle();
    };

    await receive(13);
    expect(alerts()).toEqual([["Neue Antwort von Autor 13: „Geändert“", "/m13"]]);

    await receive(14);
    expect(alerts()).toEqual([["Neue Antwort von Autor 14: „Wurzel“", "/m14"]]);

    fetch.mockImplementation(() => Promise.resolve(new Response(null, { status: 204 })));
    await receive(15);
    expect(alerts()).toEqual([["Neue Antwort von Autor 14: „Wurzel“", "/m14"]]);
  });
});
