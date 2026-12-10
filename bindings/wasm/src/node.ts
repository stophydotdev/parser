import { readFile } from "node:fs/promises";
import { engineFor } from "./parse.js";

export type * from "./types.js";

const engine = engineFor(() => readFile(new URL("./engine_bg.wasm", import.meta.url)));

/** Converts a document of any supported format to Markdown, one page at a time. */
export const parse = engine.parse;

/**
 * Counts the pages `parse` would report as `totalPages`, reading as little as the format
 * allows: a PDF's page tree, a presentation's slides, a workbook's visible sheets.
 */
export const pageCount = engine.pageCount;
