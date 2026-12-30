<script lang="ts">
  import { isPainted } from "#lib/painted";
  import { api, openExternal } from "#lib/api";
  import { userMessage } from "#lib/errors";
  import { t } from "#lib/i18n";
  import { toasts } from "#lib/toast.svelte";
  import { blocksFrameContextMenu, frameClientPoint, inlineImageFromTarget } from "#lib/frame-menu";
  import { copyInlineImage, extractInlineImageForSave, InlineImageError } from "#lib/inline-image";
  import { applyZoomAction, loadZoom, saveZoom, zoomKeyAction, zoomWheelAction, ZOOM_DEFAULT, type ZoomAction } from "#lib/reader-zoom";
  import { createLinkGate, labelOf } from "#lib/link-safety";
  import LinkWarningDialog from "./LinkWarningDialog.svelte";
  import Menu from "./Menu.svelte";
  import { createHeightGuard, createMeasureScheduler, frameHeight } from "#lib/frame-size";
  import { theme } from "#lib/theme.svelte";
  import { adaptDarkMailHtml, adaptLightMailHtml, DARK_MAIL_PALETTE } from "#lib/dark-mail";

  // Renders backend-sanitized HTML in a sandboxed frame: no scripts (no allow-scripts),
  // same origin only so the parent can size it and intercept link clicks.
  let { html, title, originalColours = false }: { html: string; title: string; originalColours?: boolean } = $props();

  let frame: HTMLIFrameElement;
  const INITIAL_HEIGHT = 120;
  let height = $state(INITIAL_HEIGHT);
  const guard = createHeightGuard(INITIAL_HEIGHT);
  const scheduler = createMeasureScheduler(measure);

  const BASE_STYLE = `
    :root { color-scheme: light; }
    html, body { margin: 0; padding: 0; background: #ffffff; }
    /* Only horizontal scrolling lives in the frame; the reader pane is the vertical scroller.
       Mindy owns this: mail CSS can name neither :root nor html, and cannot outweigh :root > body. */
    :root { overflow-x: auto !important; overflow-y: hidden !important; }
    :root > body { overflow: visible !important; }
    body {
      padding: 4px 2px 16px;
      font-family: "Segoe UI Variable Text", "Segoe UI", system-ui, -apple-system, "Helvetica Neue", Arial, sans-serif;
      font-size: 14px; line-height: 1.55; color: #172033;
      overflow-wrap: break-word; word-break: normal;
    }
    img, video { max-width: 100%; height: auto; }
    /* Blocked remote images lose their src in the sanitizer; hide the empty box and alt text. */
    img:not([src]), img[src=""] { display: none; }
    /* break-word (unlike anywhere/break-all) does not shrink min-content, so table columns never collapse to one letter per line; wide tables scroll horizontally. */
    table { max-width: 100%; }
    th, td { overflow-wrap: normal; word-break: normal; }
    td a, th a { overflow-wrap: anywhere; }
    pre, code { font-family: "Cascadia Mono", Consolas, ui-monospace, monospace; font-size: 13px; white-space: pre-wrap; }
    blockquote { margin: 8px 0; padding: 0 0 0 12px; border-left: 3px solid #dfe3e8; color: #526071; }
    a { color: #0a7f7d; }
    a:hover { text-decoration-thickness: 2px; }
    hr { border: 0; border-top: 1px solid #eceff3; }
  `;

  const DARK_BASE_STYLE = `
    :root { color-scheme: dark; }
    html, body { margin: 0; padding: 0; background: ${DARK_MAIL_PALETTE.canvas}; }
    /* Only horizontal scrolling lives in the frame; the reader pane is the vertical scroller.
       Mindy owns this: mail CSS can name neither :root nor html, and cannot outweigh :root > body. */
    :root { overflow-x: auto !important; overflow-y: hidden !important; }
    :root > body { overflow: visible !important; }
    body {
      padding: 4px 2px 16px;
      font-family: "Segoe UI Variable Text", "Segoe UI", system-ui, -apple-system, "Helvetica Neue", Arial, sans-serif;
      font-size: 14px; line-height: 1.55; color: ${DARK_MAIL_PALETTE.textPrimary};
      overflow-wrap: break-word; word-break: normal;
    }
    img, video { max-width: 100%; height: auto; }
    /* Blocked remote images lose their src in the sanitizer; hide the empty box and alt text. */
    img:not([src]), img[src=""] { display: none; }
    /* break-word (unlike anywhere/break-all) does not shrink min-content, so table columns never collapse to one letter per line; wide tables scroll horizontally. */
    table { max-width: 100%; }
    th, td { overflow-wrap: normal; word-break: normal; }
    td a, th a { overflow-wrap: anywhere; }
    pre, code { font-family: "Cascadia Mono", Consolas, ui-monospace, monospace; font-size: 13px; white-space: pre-wrap; }
    blockquote { margin: 8px 0; padding: 0 0 0 12px; border-left: 3px solid ${DARK_MAIL_PALETTE.borderDefault}; color: ${DARK_MAIL_PALETTE.textSecondary}; }
    a { color: ${DARK_MAIL_PALETTE.link}; }
    a:hover { text-decoration-thickness: 2px; }
    hr { border: 0; border-top: 1px solid ${DARK_MAIL_PALETTE.borderSubtle}; }
  `;

  const dark = $derived(!originalColours && theme.resolved.scheme === "dark" && theme.darkMessages);

  const srcdoc = $derived(
    dark
      ? `<!doctype html><html><head><meta charset="utf-8">` +
          `<meta name="color-scheme" content="dark"><base target="_blank"><style>${DARK_BASE_STYLE}</style></head>` +
          `<body>${adaptDarkMailHtml(html)}</body></html>`
      : `<!doctype html><html><head><meta charset="utf-8">` +
          `<meta name="color-scheme" content="light"><base target="_blank"><style>${BASE_STYLE}</style></head>` +
          `<body>${adaptLightMailHtml(html)}</body></html>`,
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

  let pending = $state<{ href: string; shownHost: string; realHost: string } | null>(null);
  let imageMenu = $state<{ x: number; y: number; img: HTMLImageElement } | null>(null);
  const imageMenuItems = $derived.by(() => {
    const img = imageMenu?.img;
    if (!img) return [];
    return [
      { label: t("reader.image.copy"), icon: "copy", run: () => void handleCopyImage(img) },
      { label: t("reader.image.save"), icon: "download", run: () => void handleSaveImage(img) },
    ];
  });

  async function handleCopyImage(img: HTMLImageElement) {
    try {
      await copyInlineImage(img);
      toasts.success(t("reader.image.copied"));
    } catch (error) {
      if (error instanceof InlineImageError && error.code === "cross_origin") {
        toasts.error(t("reader.image.copyCrossOrigin"));
      } else {
        toasts.error(t("reader.image.copyFailed"));
      }
    }
  }

  async function handleSaveImage(img: HTMLImageElement) {
    try {
      const { bytes, suggestedName } = await extractInlineImageForSave(img);
      const path = await api.saveInlineImage(Array.from(bytes), suggestedName);
      if (path) toasts.success(t("reader.image.saved", { path }));
    } catch (error) {
      if (error instanceof InlineImageError && error.code === "cross_origin") {
        toasts.error(t("reader.image.saveCrossOrigin"));
      } else if (error instanceof InlineImageError) {
        toasts.error(t("reader.image.saveReadFailed"));
      } else {
        toasts.error(t("reader.image.saveFailed", { reason: userMessage(error) }));
      }
    }
  }

  function open(href: string) {
    openExternal(href)
      .then((opened) => {
        if (!opened) toasts.info(t("reader.linkUnsupported"));
      })
      .catch(() => toasts.error(t("reader.linkOpenFailed")));
  }

  const gate = createLinkGate(open);

  function confirmOpen() {
    gate.confirm();
    pending = null;
  }

  // Delegated link interception. Installed as soon as the srcdoc document exists (not only on load),
  // so no click can navigate before the check; idempotent per document.
  let guardedDoc: Document | null = null;
  let guardCleanup: (() => void) | null = null;
  let earlyRaf = 0;

  // Only images that are actually painted contribute alt text (the frame CSS hides src-less images).
  const imgRendered = isPainted;

  function installLinkGuards(doc: Document) {
    if (guardedDoc === doc) return;
    guardCleanup?.();
    guardedDoc = doc;
    const onclick = (event: MouseEvent) => {
      const a = linkFrom(event.target);
      if (!a) return;
      event.preventDefault();
      const href = a.getAttribute("href") ?? "";
      if (href.startsWith("#")) {
        doc.getElementById(href.slice(1))?.scrollIntoView();
        return;
      }
      gate.handle(a.href, labelOf(a as unknown as Parameters<typeof labelOf>[0], imgRendered as Parameters<typeof labelOf>[1]));
      pending = gate.pending;
    };
    // Show the real destination on hover (delegated from the parent; the frame runs no scripts).
    const onover = (event: MouseEvent) => {
      const a = linkFrom(event.target);
      if (a && !a.hasAttribute("title") && !(a.getAttribute("href") ?? "").startsWith("#")) a.title = a.href;
    };
    doc.addEventListener("click", onclick, true);
    doc.addEventListener("auxclick", onclick, true);
    doc.addEventListener("mouseover", onover);
    // The page-level suppression does not reach this document: inline images get Mindy's own menu,
    // and the native menu stays only to copy selected text, never on links.
    const oncontext = (event: MouseEvent) => {
      const img = inlineImageFromTarget(event.target);
      if (img) {
        event.preventDefault();
        const point = frameClientPoint(frame.getBoundingClientRect(), event);
        imageMenu = { x: point.x, y: point.y, img };
        return;
      }
      imageMenu = null;
      if (blocksFrameContextMenu(event.target as Element | null, doc.getSelection()?.toString() ?? "")) event.preventDefault();
    };
    const onpointerdown = () => {
      if (imageMenu) imageMenu = null;
    };
    doc.addEventListener("contextmenu", oncontext);
    doc.addEventListener("pointerdown", onpointerdown, true);
    guardCleanup = () => {
      doc.removeEventListener("contextmenu", oncontext);
      doc.removeEventListener("pointerdown", onpointerdown, true);
      doc.removeEventListener("click", onclick, true);
      doc.removeEventListener("auxclick", onclick, true);
      doc.removeEventListener("mouseover", onover);
      guardedDoc = null;
    };
  }

  // After srcdoc is set the frame's document is replaced; poll per frame until the new one exists.
  function watchForDocument() {
    cancelAnimationFrame(earlyRaf);
    let tries = 0;
    const tick = () => {
      const doc = frame?.contentDocument;
      if (doc && doc.location?.href === "about:srcdoc" && doc.documentElement) {
        installLinkGuards(doc);
        return;
      }
      if (++tries < 600) earlyRaf = requestAnimationFrame(tick);
    };
    earlyRaf = requestAnimationFrame(tick);
  }

  let zoom = $state(loadZoom());
  let indicator = $state(false);
  let indicatorTimer: ReturnType<typeof setTimeout> | undefined;

  function applyZoom() {
    const body = frame?.contentDocument?.body;
    if (body) (body.style as CSSStyleDeclaration & { zoom: string }).zoom = zoom === ZOOM_DEFAULT ? "" : String(zoom / 100);
    scheduler.schedule();
  }

  function doZoom(action: ZoomAction) {
    zoom = applyZoomAction(zoom, action);
    saveZoom(zoom);
    applyZoom();
    indicator = true;
    clearTimeout(indicatorTimer);
    indicatorTimer = setTimeout(() => (indicator = false), 1200);
  }

  function onKey(e: KeyboardEvent) {
    const action = zoomKeyAction(e);
    if (!action) return;
    e.preventDefault();
    doZoom(action);
  }

  function onWheel(e: WheelEvent) {
    const action = zoomWheelAction(e);
    if (!action) return;
    e.preventDefault(); // stop the WebView's whole-app zoom
    doZoom(action);
  }

  // The reader pane (frame wrapper's section) also zooms the body: wheel over it, keys while focused in it.
  $effect(() => {
    const pane = frame?.closest("section.reader") as HTMLElement | null;
    if (!pane) return;
    pane.addEventListener("wheel", onWheel, { passive: false });
    pane.addEventListener("keydown", onKey);
    return () => {
      pane.removeEventListener("wheel", onWheel);
      pane.removeEventListener("keydown", onKey);
      clearTimeout(indicatorTimer);
    };
  });

  let cleanup: (() => void) | null = null;

  function onload() {
    cleanup?.();
    const doc = frame?.contentDocument;
    if (!doc) return;
    installLinkGuards(doc);
    doc.addEventListener("wheel", onWheel, { passive: false });
    doc.addEventListener("keydown", onKey);
    applyZoom();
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
      doc.removeEventListener("wheel", onWheel);
      doc.removeEventListener("keydown", onKey);
      doc.removeEventListener("load", late, true);
      doc.removeEventListener("error", hideBroken, true);
    };
  }

  $effect(() => {
    void srcdoc;
    imageMenu = null;
    watchForDocument();
    height = INITIAL_HEIGHT;
    guard.reset(INITIAL_HEIGHT);
    return () => {
      scheduler.cancel();
      cancelAnimationFrame(earlyRaf);
      guardCleanup?.();
      cleanup?.();
      cleanup = null;
    };
  });
</script>

<div class="wrap">
<iframe
  bind:this={frame}
  class:dark
  {title}
  sandbox="allow-same-origin"
  referrerpolicy="no-referrer"
  {srcdoc}
  style:height="{height}px"
  {onload}
></iframe>
{#if indicator}<div class="zoom-indicator" role="status">{zoom}%</div>{/if}
{#if imageMenu}
  <Menu
    x={imageMenu.x}
    y={imageMenu.y}
    label={t("reader.image.menuLabel")}
    items={imageMenuItems}
    onclose={() => (imageMenu = null)}
  />
{/if}
{#if pending}
  <LinkWarningDialog
    shownHost={pending.shownHost}
    realHost={pending.realHost}
    onconfirm={confirmOpen}
    oncancel={() => {
      gate.cancel();
      pending = null;
    }}
  />
{/if}
</div>

<style>
  .wrap {
    position: relative;
  }
  .zoom-indicator {
    position: sticky;
    bottom: 12px;
    float: right;
    margin: -40px 12px 0 0;
    padding: 4px 10px;
    border-radius: 999px;
    background: var(--chip-scrim-bg);
    color: var(--chip-scrim-text);
    font-size: 12px;
    font-variant-numeric: tabular-nums;
    pointer-events: none;
  }
  iframe {
    display: block;
    width: 100%;
    border: 0;
    background: var(--mail-sheet-bg);
  }
  iframe.dark {
    background: var(--canvas-content);
  }
</style>
