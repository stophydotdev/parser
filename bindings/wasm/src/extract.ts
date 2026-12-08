import init, { extractDocument, type InitInput } from "./engine.js";
import type { ExtractedDocument, ExtractOptions } from "./types.js";

/** Makes `extract` for a runtime, given how that runtime reads the engine's WebAssembly. */
export function extractor(wasm: () => InitInput | Promise<InitInput>) {
  let ready: Promise<unknown> | undefined;
  return async (
    input: Uint8Array | ArrayBuffer | Blob,
    options: ExtractOptions = {},
  ): Promise<ExtractedDocument> => {
    ready ??= init({ module_or_path: wasm() }).catch((error: unknown) => {
      ready = undefined;
      throw error;
    });
    await ready;
    const buffer = input instanceof Blob ? await input.arrayBuffer() : input;
    const bytes = buffer instanceof Uint8Array ? buffer : new Uint8Array(buffer);
    return JSON.parse(extractDocument(bytes, JSON.stringify(options)));
  };
}
