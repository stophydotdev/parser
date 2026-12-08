import { readFile } from "node:fs/promises";
import { extractor } from "./extract.js";

export type * from "./types.js";

/** Converts a document of any supported format to Markdown, one page at a time. */
export const extract = extractor(() => readFile(new URL("./engine_bg.wasm", import.meta.url)));
