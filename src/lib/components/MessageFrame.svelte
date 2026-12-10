<script lang="ts">
  import { openExternal } from "#lib/api";
  import { toasts } from "#lib/toast.svelte";
  import { createHeightGuard, createMeasureScheduler, frameHeight } from "#lib/frame-size";

  // Renders backend-sanitized HTML in a sandboxed frame: no scripts (no allow-scripts),
  // same origin only so the parent can size it and intercept link clicks.
  let { html, title }: { html: string; title: string } = $props();

  let frame: HTMLIFrameElement;
  const INITIAL_HEIGHT = 120;
  let height = $state(INITIAL_HEIGHT);
  const guard = createHeightGuard(INITIAL_HEIGHT);
  const scheduler = createMeasureScheduler(measure);

  const BASE_STYLE = `
    :root { color-scheme: light; }
    html, body { margin: 0; padding: 0; background: #ffffff; }
    /* Only horizontal scrolling lives in the frame; the reader pane is the vertical scroller. */
    html { overflow-x: auto; overflow-y: hidden; }
    body {
      padding: 4px 2px 16px;
      font-family: "Segoe UI Variable Text", "Segoe UI", system-ui, -apple-system, "Helvetica Neue", Arial, sans-serif;
      font-size: 14px; line-height: 1.55; color: #172033;
      overflow-wrap: anywhere; word-break: break-word;
    }
    img, video { max-width: 100%; height: auto; }
    /* Blocked remote images lose their src in the sanitizer; hide the empty box and alt text. */
    img:not([src]), img[src=""] { display: none; }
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
    // Body height tracks content and can shrink; the viewport/client gap is the horizontal scrollbar.
    const root = doc.documentElement;
    const next = frameHeight({
      bodyHeight: doc.body?.getBoundingClientRect().height ?? 0,
      bodyScrollHeight: doc.body?.scrollHeight ?? 0,
      viewportHeight: doc.defaultView?.innerHeight ?? root.clientHeight,
      rootClientHeight: root.clientHeight,
    });
    const apply = guard.next(next);
    if (apply !== null) height = apply;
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
    const observer = new ResizeObserver(() => scheduler.schedule());
    if (doc.body) observer.observe(doc.body);
    const late = () => scheduler.schedule();
    doc.addEventListener("load", late, true);
    // An image that cannot load (broken data, missing target) leaves a broken-image box: hide it.
    const hideBroken = (event: Event) => {
      const t = event.target as HTMLElement | null;
      if (t?.tagName === "IMG") t.style.display = "none";
      scheduler.schedule();
    };
    doc.addEventListener("error", hideBroken, true);
    doc.querySelectorAll("img").forEach((img) => {
      if (img.complete && img.naturalWidth === 0) img.style.display = "none";
    });
    measure();
    cleanup = () => {
      observer.disconnect();
      doc.removeEventListener("click", onclick);
      doc.removeEventListener("auxclick", onclick);
      doc.removeEventListener("load", late, true);
      doc.removeEventListener("error", hideBroken, true);
    };
  }

  $effect(() => {
    void srcdoc;
    height = INITIAL_HEIGHT;
    guard.reset(INITIAL_HEIGHT);
    return () => {
      scheduler.cancel();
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
