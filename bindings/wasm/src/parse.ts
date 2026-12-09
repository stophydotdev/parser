import init, { parseDocument, type InitInput } from "./engine.js";
import type { Document, ParseOptions } from "./types.js";

/** Makes `parse` for a runtime, given how that runtime reads the engine's WebAssembly. */
export function parserFor(wasm: () => InitInput | Promise<InitInput>) {
  let ready: Promise<unknown> | undefined;
  return async (
    input: Uint8Array | ArrayBuffer | Blob,
    options: ParseOptions = {},
  ): Promise<Document> => {
    ready ??= init({ module_or_path: wasm() }).catch((error: unknown) => {
      ready = undefined;
      throw error;
    });
    await ready;
    const buffer = input instanceof Blob ? await input.arrayBuffer() : input;
    const bytes = buffer instanceof Uint8Array ? buffer : new Uint8Array(buffer);
    return JSON.parse(parseDocument(bytes, JSON.stringify(options)));
  };
}
