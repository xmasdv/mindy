// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from "vitest";
import {
  copyInlineImage,
  extensionForImageMime,
  extractInlineImageForSave,
  extractInlineImagePngBlob,
  InlineImageError,
  parseDataImageUri,
  suggestInlineImageFilename,
} from "./inline-image";

// Tiny valid 1x1 PNG base64.
const PNG_BASE64 = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==";
const PNG_DATA_URI = `data:image/png;base64,${PNG_BASE64}`;
const JPEG_DATA_URI = "data:image/jpeg;base64,/9j/4AAQSkZJRgABAQAAAQABAAD/";

function makeLoadedImg(src: string, alt = ""): HTMLImageElement {
  const img = document.createElement("img");
  img.setAttribute("src", src);
  if (alt) img.setAttribute("alt", alt);
  Object.defineProperty(img, "complete", { value: true, configurable: true });
  Object.defineProperty(img, "naturalWidth", { value: 32, configurable: true });
  Object.defineProperty(img, "naturalHeight", { value: 24, configurable: true });
  return img;
}

describe("inline-image helpers", () => {
  afterEach(() => {
    vi.restoreAllMocks();
  });

  it("parses data:image/* URIs and rejects invalid or non-image URIs", () => {
    const png = parseDataImageUri(PNG_DATA_URI);
    expect(png?.mime).toBe("image/png");
    expect(png?.bytes.slice(0, 4)).toEqual(new Uint8Array([0x89, 0x50, 0x4e, 0x47]));

    const jpg = parseDataImageUri(JPEG_DATA_URI);
    expect(jpg?.mime).toBe("image/jpeg");
    expect(jpg?.bytes.slice(0, 2)).toEqual(new Uint8Array([0xff, 0xd8]));

    expect(parseDataImageUri("https://example.com/a.png")).toBeNull();
    expect(parseDataImageUri("data:text/plain;base64,SGVsbG8=")).toBeNull();
    expect(parseDataImageUri("data:image/png;base64,")).toBeNull();
    expect(parseDataImageUri("data:image/png;base64,%%%invalid%%%")).toBeNull();
  });

  it("maps known raster MIME types to extensions", () => {
    expect(extensionForImageMime("image/png")).toBe("png");
    expect(extensionForImageMime("image/jpeg")).toBe("jpg");
    expect(extensionForImageMime("image/gif")).toBe("gif");
    expect(extensionForImageMime("image/webp")).toBe("webp");
    expect(extensionForImageMime("image/svg+xml")).toBeNull();
  });

  it("derives safe suggested filenames from URL basename, alt text, or fallback", () => {
    expect(
      suggestInlineImageFilename(makeLoadedImg("https://cdn.example.com/photos/sunset-2026.jpg?v=1", "Ignored alt"), "png"),
    ).toBe("sunset-2026.png");
    expect(
      suggestInlineImageFilename(makeLoadedImg(JPEG_DATA_URI, "Quarterly chart: Q4/2026"), "jpg"),
    ).toBe("Quarterly chart Q4 2026.jpg");
    expect(suggestInlineImageFilename(makeLoadedImg(PNG_DATA_URI), "png")).toBe("image.png");
    expect(suggestInlineImageFilename(makeLoadedImg(PNG_DATA_URI, "///..."), "png")).toBe("image.png");
  });

  it("decodes data:image/png directly for copy without touching canvas or network", async () => {
    const createSpy = vi.spyOn(document, "createElement");
    const fetchSpy = vi.spyOn(globalThis, "fetch");
    const img = makeLoadedImg(PNG_DATA_URI, "Logo");

    const blob = await extractInlineImagePngBlob(img);
    expect(blob.type).toBe("image/png");
    expect(blob.size).toBeGreaterThan(20);
    expect(createSpy).not.toHaveBeenCalledWith("canvas");
    expect(fetchSpy).not.toHaveBeenCalled();
  });

  it("rasterizes non-PNG images via offscreen canvas and reports tainted cross-origin errors cleanly", async () => {
    const fetchSpy = vi.spyOn(globalThis, "fetch");
    const drawImage = vi.fn();
    const toBlob = vi.fn((cb: BlobCallback) => {
      cb(new Blob([new Uint8Array([1, 2, 3])], { type: "image/png" }));
    });
    const fakeCanvas = {
      width: 0,
      height: 0,
      getContext: () => ({ drawImage }),
      toBlob,
    } as unknown as HTMLCanvasElement;
    const origCreate = document.createElement.bind(document);
    vi.spyOn(document, "createElement").mockImplementation(((tag: string) =>
      tag === "canvas" ? fakeCanvas : origCreate(tag)) as typeof document.createElement);

    const jpgImg = makeLoadedImg(JPEG_DATA_URI, "Photo");
    const blob = await extractInlineImagePngBlob(jpgImg);
    expect(drawImage).toHaveBeenCalledWith(jpgImg, 0, 0);
    expect(fakeCanvas.width).toBe(32);
    expect(fakeCanvas.height).toBe(24);
    expect(blob.type).toBe("image/png");
    expect(fetchSpy).not.toHaveBeenCalled();

    // Tainted cross-origin canvas throws SecurityError on toBlob.
    toBlob.mockImplementationOnce(() => {
      const err = new Error("Tainted canvas");
      err.name = "SecurityError";
      throw err;
    });
    const remoteImg = makeLoadedImg("https://cdn.example.com/photo.jpg", "Remote");
    await expect(extractInlineImagePngBlob(remoteImg)).rejects.toMatchObject({
      name: "InlineImageError",
      code: "cross_origin",
    });
    expect(fetchSpy).not.toHaveBeenCalled();
  });

  it("writes a PNG ClipboardItem via navigator.clipboard.write", async () => {
    const write = vi.fn().mockResolvedValue(undefined);
    const FakeClipboardItem = class {
      items: Record<string, Blob>;
      constructor(items: Record<string, Blob>) {
        this.items = items;
      }
    };
    vi.stubGlobal("ClipboardItem", FakeClipboardItem);
    Object.defineProperty(navigator, "clipboard", {
      value: { write },
      configurable: true,
    });

    const copying = copyInlineImage(makeLoadedImg(PNG_DATA_URI));
    // Before any await: WebKit only accepts a write made inside the user's click.
    expect(write).toHaveBeenCalledTimes(1);
    await copying;
    const [arg] = write.mock.calls[0];
    expect(arg).toHaveLength(1);
    const blob = await (arg[0] as unknown as { items: Record<string, Promise<Blob>> }).items["image/png"];
    expect(blob.type).toBe("image/png");

    // The reason of a failed extraction wins over the clipboard's generic refusal.
    write.mockRejectedValueOnce(new Error("NotAllowedError"));
    const unloaded = document.createElement("img");
    unloaded.setAttribute("src", "https://cdn.example.com/a.png");
    await expect(copyInlineImage(unloaded)).rejects.toMatchObject({ code: "invalid_image" });
  });

  it("preserves original bytes and extension for data:image/jpeg when saving", async () => {
    const img = makeLoadedImg(JPEG_DATA_URI, "Holiday photo");
    const { bytes, suggestedName } = await extractInlineImageForSave(img);
    expect(suggestedName).toBe("Holiday photo.jpg");
    expect(bytes.slice(0, 2)).toEqual(new Uint8Array([0xff, 0xd8]));
  });

  it("throws invalid_image when an unloaded image is passed to rasterization", async () => {
    const img = document.createElement("img");
    img.setAttribute("src", "https://cdn.example.com/a.png");
    Object.defineProperty(img, "complete", { value: false, configurable: true });
    Object.defineProperty(img, "naturalWidth", { value: 0, configurable: true });
    await expect(extractInlineImageForSave(img)).rejects.toBeInstanceOf(InlineImageError);
  });
});
