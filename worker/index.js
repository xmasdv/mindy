/**
 * Minimal Cloudflare Worker for /video/* byte-range requests.
 *
 * Cloudflare Workers static assets ignore the Range header and always return 200 OK
 * with the full file. Safari and iOS browsers require 206 Partial Content to play
 * and seek MP4 video. All other paths bypass this script via run_worker_first.
 */

/**
 * Parse a single byte-range header value against a known total length.
 * Returns:
 * - { kind: "ignore" } for malformed or multi-range headers (RFC 9110: serve 200)
 * - { kind: "unsatisfiable" } for out-of-bounds or zero-length suffix ranges (416)
 * - { kind: "range", start, end } for a single valid range (206)
 *
 * @param {string} header
 * @param {number} total
 * @returns {{ kind: "ignore" } | { kind: "unsatisfiable" } | { kind: "range", start: number, end: number }}
 */
function parseByteRange(header, total) {
  const match = /^bytes=(.+)$/i.exec(header.trim());
  if (!match) return { kind: "ignore" };

  const spec = match[1].trim();
  if (spec.includes(",")) return { kind: "ignore" };

  const parts = /^(\d*)-(\d*)$/.exec(spec);
  if (!parts) return { kind: "ignore" };

  const [, startStr, endStr] = parts;
  if (startStr === "" && endStr === "") return { kind: "ignore" };

  if (startStr === "") {
    const suffixLength = Number(endStr);
    if (!Number.isSafeInteger(suffixLength)) return { kind: "ignore" };
    if (suffixLength === 0 || total === 0) return { kind: "unsatisfiable" };
    return {
      kind: "range",
      start: Math.max(0, total - suffixLength),
      end: total - 1,
    };
  }

  const start = Number(startStr);
  if (!Number.isSafeInteger(start)) return { kind: "ignore" };

  if (endStr === "") {
    if (start >= total) return { kind: "unsatisfiable" };
    return { kind: "range", start, end: total - 1 };
  }

  const end = Number(endStr);
  if (!Number.isSafeInteger(end) || start > end) return { kind: "ignore" };
  if (start >= total) return { kind: "unsatisfiable" };

  return { kind: "range", start, end: Math.min(end, total - 1) };
}

/**
 * Stream only the [start, end] byte slice from a ReadableStream without
 * buffering the full asset in Worker memory.
 *
 * @param {ReadableStream<Uint8Array>} body
 * @param {number} start
 * @param {number} end
 * @returns {ReadableStream<Uint8Array>}
 */
function sliceStream(body, start, end) {
  const reader = body.getReader();
  let offset = 0;

  return new ReadableStream({
    async pull(controller) {
      while (true) {
        const { done, value } = await reader.read();
        if (done) {
          controller.close();
          return;
        }

        const chunkStart = offset;
        const chunkEnd = offset + value.byteLength - 1;
        offset += value.byteLength;

        if (chunkEnd < start) {
          continue;
        }

        const sliceFrom = Math.max(0, start - chunkStart);
        const sliceTo = Math.min(value.byteLength, end - chunkStart + 1);
        if (sliceTo > sliceFrom) {
          controller.enqueue(value.subarray(sliceFrom, sliceTo));
        }

        if (chunkEnd >= end) {
          await reader.cancel();
          controller.close();
          return;
        }
        return;
      }
    },
    cancel(reason) {
      return reader.cancel(reason);
    },
  });
}

export default {
  /**
   * @param {Request} request
   * @param {{ ASSETS: { fetch: (req: Request) => Promise<Response> } }} env
   * @returns {Promise<Response>}
   */
  async fetch(request, env) {
    const url = new URL(request.url);
    if (!url.pathname.startsWith("/video/")) {
      return env.ASSETS.fetch(request);
    }

    if (request.method !== "GET" && request.method !== "HEAD") {
      return new Response(null, {
        status: 405,
        headers: { Allow: "GET, HEAD" },
      });
    }

    const forwardHeaders = new Headers(request.headers);
    forwardHeaders.delete("Range");
    forwardHeaders.delete("If-Range");

    const assetRes = await env.ASSETS.fetch(
      new Request(request.url, {
        method: "GET",
        headers: forwardHeaders,
      }),
    );

    if (assetRes.status !== 200) {
      if (request.method === "HEAD" && assetRes.body) {
        await assetRes.body.cancel();
      }
      return request.method === "HEAD"
        ? new Response(null, { status: assetRes.status, headers: assetRes.headers })
        : assetRes;
    }

    const headers = new Headers(assetRes.headers);
    headers.set("Accept-Ranges", "bytes");

    const rangeHeader = request.headers.get("Range");
    const ifRange = request.headers.get("If-Range");
    const etag = assetRes.headers.get("ETag");

    const ifRangeMatches = !ifRange || (etag !== null && ifRange.trim() === etag);
    // Byte offsets only mean something on the stored bytes: a compressed response is sent whole.
    const encoded = assetRes.headers.has("Content-Encoding");
    if (!rangeHeader || !ifRangeMatches || encoded) {
      if (encoded) headers.delete("Accept-Ranges");
      if (request.method === "HEAD") {
        if (assetRes.body) await assetRes.body.cancel();
        return new Response(null, { status: 200, headers });
      }
      return new Response(assetRes.body, { status: 200, headers });
    }

    const contentLengthHeader = assetRes.headers.get("Content-Length");
    let total = contentLengthHeader !== null ? Number(contentLengthHeader) : NaN;
    let bodyStream = assetRes.body;

    if (!Number.isSafeInteger(total) || total < 0) {
      if (!assetRes.body) {
        return new Response(null, { status: 200, headers });
      }
      if (request.method === "HEAD") {
        total = 0;
        const reader = assetRes.body.getReader();
        while (true) {
          const { done, value } = await reader.read();
          if (done) break;
          total += value.byteLength;
        }
        bodyStream = null;
      } else {
        const buf = await assetRes.arrayBuffer();
        total = buf.byteLength;
        bodyStream = new Response(buf).body;
      }
    }

    const parsed = parseByteRange(rangeHeader, total);
    if (parsed.kind === "ignore") {
      if (request.method === "HEAD") {
        if (bodyStream) await bodyStream.cancel();
        return new Response(null, { status: 200, headers });
      }
      return new Response(bodyStream, { status: 200, headers });
    }

    if (parsed.kind === "unsatisfiable") {
      if (bodyStream) {
        await bodyStream.cancel();
      }
      headers.set("Content-Range", `bytes */${total}`);
      headers.set("Content-Length", "0");
      return new Response(null, { status: 416, headers });
    }

    const { start, end } = parsed;
    const length = end - start + 1;
    headers.set("Content-Range", `bytes ${start}-${end}/${total}`);
    headers.set("Content-Length", String(length));

    if (request.method === "HEAD" || !bodyStream) {
      if (bodyStream) {
        await bodyStream.cancel();
      }
      return new Response(null, { status: 206, headers });
    }

    const sliced = sliceStream(bodyStream, start, end);
    if (typeof FixedLengthStream === "function") {
      const { readable, writable } = new FixedLengthStream(length);
      sliced.pipeTo(writable).catch(() => {});
      return new Response(readable, { status: 206, headers });
    }

    return new Response(sliced, { status: 206, headers });
  },
};
