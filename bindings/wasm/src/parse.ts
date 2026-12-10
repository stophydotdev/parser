import init, { countPages, parseDocument, type InitInput } from "./engine.js";
import type { Document, PageCountOptions, ParseOptions } from "./types.js";

type Input = Uint8Array | ArrayBuffer | Blob;

/**
 * Makes `parse` and `pageCount` for a runtime, given how that runtime reads the engine's
 * WebAssembly.
 */
export function engineFor(wasm: () => InitInput | Promise<InitInput>) {
  let ready: Promise<unknown> | undefined;
  const bytesOf = async (input: Input): Promise<Uint8Array> => {
    ready ??= init({ module_or_path: wasm() }).catch((error: unknown) => {
      ready = undefined;
      throw error;
    });
    await ready;
    const buffer = input instanceof Blob ? await input.arrayBuffer() : input;
    return buffer instanceof Uint8Array ? buffer : new Uint8Array(buffer);
  };
  return {
    parse: async (input: Input, options: ParseOptions = {}): Promise<Document> =>
      JSON.parse(parseDocument(await bytesOf(input), JSON.stringify(options))),
    pageCount: async (input: Input, options: PageCountOptions = {}): Promise<number> =>
      countPages(await bytesOf(input), JSON.stringify(options)),
  };
}
