// @vitest-environment happy-dom
import { cleanup, render } from "@testing-library/svelte";
import { createRawSnippet, tick } from "svelte";
import { afterEach, describe, expect, it } from "vitest";
import Layout from "./+layout.svelte";

afterEach(cleanup);

function linksFixture() {
  return createRawSnippet(() => ({
    render: () => `<div id="nav-fixture">
      <a id="ext-https" href="https://example.com/phish"><span>External</span></a>
      <a id="ext-text" href="https://example.com/text">DirectText</a>
      <a id="ext-blank" href="https://example.com/blank" target="_blank">Blank</a>
      <a id="ext-lookalike" href="https://tauri.localhost.evil.com/">Lookalike</a>
      <a id="ext-port" href="http://tauri.localhost:9999/">Port</a>
      <a id="ext-cred" href="http://user@tauri.localhost/">Cred</a>
      <a id="ext-about" href="about:blank">About</a>
      <a id="ext-blob" href="blob:http://tauri.localhost/1234">Blob</a>
      <a id="ext-data" href="data:text/html,<h1>x</h1>">Data</a>
      <a id="ext-file" href="file:///etc/passwd">File</a>
      <a id="ext-js" href="javascript:alert(1)">JS</a>
      <a id="ext-mailto" href="mailto:user@example.com">Mailto</a>
      <a id="ext-tauri-evil" href="tauri://evil.com/pwn">TauriEvil</a>
      <a id="app-rel" href="/compose?accountId=1">Compose</a>
      <a id="app-hash" href="#section">Hash</a>
    </div>`,
  }));
}

describe("+layout external navigation guard", () => {
  for (const baseUrl of ["http://tauri.localhost/", "tauri://localhost/"]) {
    it(`blocks external, port, credential, non-app, and Text-node link clicks under ${baseUrl} while allowing in-app routes`, async () => {
      (window as unknown as { happyDOM: { setURL(url: string): void } }).happyDOM.setURL(baseUrl);
      const { container } = render(Layout, { children: linksFixture() });
      await tick();

      const blockedIds = [
        "ext-https",
        "ext-text",
        "ext-blank",
        "ext-lookalike",
        "ext-port",
        "ext-cred",
        "ext-about",
        "ext-blob",
        "ext-data",
        "ext-file",
        "ext-js",
        "ext-mailto",
        "ext-tauri-evil",
      ];
      for (const id of blockedIds) {
        const anchor = container.querySelector<HTMLAnchorElement>(`#${id}`)!;
        const click = new MouseEvent("click", { bubbles: true, cancelable: true });
        anchor.dispatchEvent(click);
        expect(click.defaultPrevented, `${baseUrl} click #${id}`).toBe(true);

        const aux = new MouseEvent("auxclick", { bubbles: true, cancelable: true, button: 1 });
        anchor.dispatchEvent(aux);
        expect(aux.defaultPrevented, `${baseUrl} auxclick #${id}`).toBe(true);
      }

      const textNode = container.querySelector("#ext-text")!.firstChild!;
      const textClick = new MouseEvent("click", { bubbles: true, cancelable: true });
      textNode.dispatchEvent(textClick);
      expect(textClick.defaultPrevented, `${baseUrl} Text-node click`).toBe(true);

      for (const allowedId of ["app-rel", "app-hash"]) {
        const anchor = container.querySelector<HTMLAnchorElement>(`#${allowedId}`)!;
        const click = new MouseEvent("click", { bubbles: true, cancelable: true });
        anchor.dispatchEvent(click);
        expect(click.defaultPrevented, `${baseUrl} allowed #${allowedId}`).toBe(false);
      }
    });
  }
});
