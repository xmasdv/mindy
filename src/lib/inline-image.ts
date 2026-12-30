// Local, in-memory inline image extraction for the message reader context menu.
// Never performs any extra network fetch: reads bytes directly from `data:image/...` URIs
// or rasterizes the already-loaded `<img>` onto an offscreen canvas.

export type InlineImageErrorCode =
  | "invalid_image"
  | "cross_origin"
  | "canvas_unavailable"
  | "encode_failed"
  | "clipboard_unavailable";

export class InlineImageError extends Error {
  readonly code: InlineImageErrorCode;
  constructor(code: InlineImageErrorCode, message?: string) {
    super(message ?? code);
    this.name = "InlineImageError";
    this.code = code;
  }
}

export interface ParsedDataImage {
  mime: string;
  bytes: Uint8Array<ArrayBuffer>;
}

const MIME_TO_EXT: Record<string, string> = {
  "image/png": "png",
  "image/jpeg": "jpg",
  "image/jpg": "jpg",
  "image/gif": "gif",
  "image/webp": "webp",
  "image/bmp": "bmp",
  "image/avif": "avif",
};

const MAX_STEM_CHARS = 80;

/** Maps a supported raster image MIME type to its canonical file extension. */
export function extensionForImageMime(mime: string): string | null {
  return MIME_TO_EXT[mime.trim().toLowerCase()] ?? null;
}

/**
 * Parses a `data:image/...` URI into its lowercase MIME type and decoded bytes.
 * Returns `null` for non-`data:image/` URIs, empty payloads, or malformed encodings.
 */
export function parseDataImageUri(src: string): ParsedDataImage | null {
  if (!src.slice(0, 5).toLowerCase().startsWith("data:")) return null;
  const comma = src.indexOf(",");
  if (comma < 0) return null;
  const meta = src.slice(5, comma);
  const payload = src.slice(comma + 1);
  const parts = meta
    .split(";")
    .map((p) => p.trim())
    .filter(Boolean);
  const mime = (parts[0] ?? "").toLowerCase();
  if (!mime.startsWith("image/")) return null;
  const isBase64 = parts.slice(1).some((p) => p.toLowerCase() === "base64");
  try {
    if (isBase64) {
      const cleaned = payload.replace(/\s+/g, "");
      if (!cleaned) return null;
      const binary = atob(cleaned);
      if (!binary.length) return null;
      const bytes = new Uint8Array(new ArrayBuffer(binary.length));
      for (let i = 0; i < binary.length; i++) bytes[i] = binary.charCodeAt(i);
      return { mime, bytes };
    }
    const decoded = decodeURIComponent(payload);
    const encoded = new TextEncoder().encode(decoded);
    if (!encoded.length) return null;
    const bytes = new Uint8Array(new ArrayBuffer(encoded.length));
    bytes.set(encoded);
    return { mime, bytes };
  } catch {
    return null;
  }
}

function cleanStem(raw: string): string {
  // Strip control chars, path separators and filesystem-forbidden characters.
  const cleaned = raw
    .replace(/[\u0000-\u001f\u007f<>:"/\\|?*]+/g, " ")
    .replace(/\s+/g, " ")
    .trim()
    .replace(/^[.\s]+|[.\s]+$/g, "");
  if (!cleaned) return "";
  return cleaned.slice(0, MAX_STEM_CHARS).replace(/[.\s]+$/g, "");
}

function urlBasenameStem(rawSrc: string): string {
  if (!/^https?:\/\//i.test(rawSrc)) return "";
  try {
    const url = new URL(rawSrc);
    const segments = url.pathname.split("/").filter(Boolean);
    if (!segments.length) return "";
    let last = segments[segments.length - 1];
    try {
      last = decodeURIComponent(last);
    } catch {
      // Keep raw segment when percent-encoding is malformed.
    }
    const dot = last.lastIndexOf(".");
    const withoutExt = dot > 0 ? last.slice(0, dot) : last;
    return cleanStem(withoutExt);
  } catch {
    return "";
  }
}

/**
 * Derives a clean suggested filename (`<stem>.<extension>`) from the image's URL path basename
 * (for `http(s)` images) or `alt` attribute, falling back to `image.<extension>`.
 */
export function suggestInlineImageFilename(
  img: Pick<HTMLImageElement, "alt" | "getAttribute">,
  extension: string,
): string {
  const ext = extension.replace(/^\./, "").toLowerCase() || "png";
  const rawSrc = img.getAttribute?.("src")?.trim() ?? "";
  const fromUrl = urlBasenameStem(rawSrc);
  if (fromUrl) return `${fromUrl}.${ext}`;
  const alt = img.alt?.trim() ?? img.getAttribute?.("alt")?.trim() ?? "";
  const fromAlt = cleanStem(alt);
  if (fromAlt) return `${fromAlt}.${ext}`;
  return `image.${ext}`;
}

function isSecurityError(error: unknown): boolean {
  return (
    !!error &&
    typeof error === "object" &&
    "name" in error &&
    (error as { name?: unknown }).name === "SecurityError"
  );
}

/**
 * Rasterizes an already-loaded `<img>` onto an offscreen canvas and encodes it as PNG.
 * Never performs a network request; throws `InlineImageError("cross_origin")` on tainted canvases.
 */
export async function rasterizeImageToPngBlob(img: HTMLImageElement): Promise<Blob> {
  if (!img.complete || !(img.naturalWidth > 0) || !(img.naturalHeight > 0)) {
    throw new InlineImageError("invalid_image");
  }
  const canvas = document.createElement("canvas");
  canvas.width = img.naturalWidth;
  canvas.height = img.naturalHeight;
  const ctx = canvas.getContext("2d");
  if (!ctx) throw new InlineImageError("canvas_unavailable");
  try {
    ctx.drawImage(img, 0, 0);
  } catch (error) {
    if (isSecurityError(error)) throw new InlineImageError("cross_origin");
    throw new InlineImageError("encode_failed");
  }
  return await new Promise<Blob>((resolve, reject) => {
    try {
      canvas.toBlob((blob) => {
        if (blob) resolve(blob);
        else reject(new InlineImageError("encode_failed"));
      }, "image/png");
    } catch (error) {
      if (isSecurityError(error)) reject(new InlineImageError("cross_origin"));
      else reject(new InlineImageError("encode_failed"));
    }
  });
}

/**
 * Extracts PNG bytes for clipboard copy from an already-loaded `<img>` without extra fetches.
 * `data:image/png` URIs decode directly; other formats rasterize via offscreen canvas.
 */
export async function extractInlineImagePngBlob(img: HTMLImageElement): Promise<Blob> {
  const rawSrc = img.getAttribute?.("src")?.trim() ?? "";
  const parsed = parseDataImageUri(rawSrc);
  if (parsed && parsed.mime === "image/png") {
    return new Blob([parsed.bytes], { type: "image/png" });
  }
  return await rasterizeImageToPngBlob(img);
}

/**
 * Copies an already-loaded inline image to the system clipboard as `image/png`.
 * `write` is called synchronously with a pending blob: WebKit (macOS, Linux) refuses clipboard writes
 * that start after an `await`, because the user's click no longer counts.
 */
export async function copyInlineImage(img: HTMLImageElement): Promise<void> {
  if (typeof navigator === "undefined" || !navigator.clipboard?.write || typeof ClipboardItem === "undefined") {
    throw new InlineImageError("clipboard_unavailable");
  }
  const blob = extractInlineImagePngBlob(img);
  try {
    await navigator.clipboard.write([new ClipboardItem({ "image/png": blob })]);
  } catch (error) {
    // A failed extraction is the real reason; the clipboard only reports a generic refusal.
    await blob;
    throw error;
  }
}

/**
 * Extracts raw bytes and a suggested filename for saving an inline image.
 * Preserves original bytes and extension for supported `data:image/...` URIs;
 * rasterizes other loaded images to PNG via an offscreen canvas.
 */
export async function extractInlineImageForSave(
  img: HTMLImageElement,
): Promise<{ bytes: Uint8Array<ArrayBuffer>; suggestedName: string }> {
  const rawSrc = img.getAttribute?.("src")?.trim() ?? "";
  const parsed = parseDataImageUri(rawSrc);
  if (parsed) {
    const ext = extensionForImageMime(parsed.mime);
    if (ext) {
      return {
        bytes: parsed.bytes,
        suggestedName: suggestInlineImageFilename(img, ext),
      };
    }
  }
  const pngBlob = await rasterizeImageToPngBlob(img);
  const buffer = await pngBlob.arrayBuffer();
  return {
    bytes: new Uint8Array(buffer),
    suggestedName: suggestInlineImageFilename(img, "png"),
  };
}
