import { readFile } from "node:fs/promises";
import { parserFor } from "./parse.js";

export type * from "./types.js";

/** Converts a document of any supported format to Markdown, one page at a time. */
export const parse = parserFor(() => readFile(new URL("./engine_bg.wasm", import.meta.url)));
