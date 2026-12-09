<script lang="ts">
  import { openExternal } from "$lib/api";
  import { toasts } from "$lib/toast.svelte";

  // Renders backend-sanitized HTML in a sandboxed frame: no scripts (no allow-scripts),
  // same origin only so the parent can size it and intercept link clicks.
  let { html, title }: { html: string; title: string } = $props();

  let frame: HTMLIFrameElement;
  let height = $state(120);

  const BASE_STYLE = `
    :root { color-scheme: light; }
    html, body { margin: 0; padding: 0; background: #ffffff; }
    html { overflow-x: auto; }
    body {
      padding: 4px 2px 16px;
      font-family: "Segoe UI Variable Text", "Segoe UI", system-ui, -apple-system, "Helvetica Neue", Arial, sans-serif;
      font-size: 14px; line-height: 1.55; color: #172033;
      overflow-wrap: anywhere; word-break: break-word;
    }
    img, video { max-width: 100%; height: auto; }
    /* Blocked remote images lose their src in the sanitizer; hide the empty box and alt text. */
    img:not([src]) { display: none; }
    table { max-width: 100%; }
    pre, code { font-family: "Cascadia Mono", Consolas, ui-monospace, monospace; font-size: 13px; white-space: pre-wrap; }
    blockquote { margin: 8px 0; padding: 0 0 0 12px; border-left: 3px solid #d8d2c7; color: #526071; }
    a { color: #0a7f7d; }
    a:hover { text-decoration-thickness: 2px; }
    hr { border: 0; border-top: 1px solid #e9e4da; }
  `;

  const srcdoc = $derived(
    `<!doctype html><html><head><meta charset="utf-8">` +
      `<meta name="color-scheme" content="light"><style>${BASE_STYLE}</style></head>` +
      `<body>${html}</body></html>`,
  );

  function measure() {
    const doc = frame?.contentDocument;
    if (!doc?.documentElement) return;
    // The root box height tracks content (and can shrink); body.scrollHeight catches overflow.
    const scrollbar = doc.documentElement.offsetHeight - doc.documentElement.clientHeight;
    const next = Math.ceil(Math.max(doc.documentElement.getBoundingClientRect().height, (doc.body?.scrollHeight ?? 0) + scrollbar));
    if (next && Math.abs(next - height) > 1) height = next;
  }

  function linkFrom(target: EventTarget | null): HTMLAnchorElement | null {
    // Cross-realm nodes fail `instanceof`; duck-type instead.
    let node = target as (Node & { closest?: (s: string) => Element | null }) | null;
    if (node && node.nodeType !== 1) node = node.parentNode as typeof node;
    return (node?.closest?.("a[href]") as HTMLAnchorElement | null) ?? null;
  }

  let cleanup: (() => void) | null = null;

  function onload() {
    cleanup?.();
    const doc = frame.contentDocument;
    if (!doc) return;
    const onclick = (event: MouseEvent) => {
      const a = linkFrom(event.target);
      if (!a) return;
      event.preventDefault();
      const href = a.getAttribute("href") ?? "";
      if (href.startsWith("#")) {
        doc.getElementById(href.slice(1))?.scrollIntoView();
        return;
      }
      openExternal(a.href)
        .then((opened) => {
          if (!opened) toasts.info("This link type can’t be opened.");
        })
        .catch(() => toasts.error("Could not open the link."));
    };
    doc.addEventListener("click", onclick);
    doc.addEventListener("auxclick", onclick);
    // Re-measure when content reflows (fonts, late images, window resize).
    const observer = new ResizeObserver(() => measure());
    if (doc.body) observer.observe(doc.body);
    const late = () => measure();
    doc.addEventListener("load", late, true);
    measure();
    cleanup = () => {
      observer.disconnect();
      doc.removeEventListener("click", onclick);
      doc.removeEventListener("auxclick", onclick);
      doc.removeEventListener("load", late, true);
    };
  }

  $effect(() => {
    void srcdoc;
    height = 120;
    return () => {
      cleanup?.();
      cleanup = null;
    };
  });
</script>

<iframe
  bind:this={frame}
  {title}
  sandbox="allow-same-origin"
  referrerpolicy="no-referrer"
  {srcdoc}
  style:height="{height}px"
  {onload}
></iframe>

<style>
  iframe {
    display: block;
    width: 100%;
    border: 0;
    background: #ffffff;
  }
</style>
