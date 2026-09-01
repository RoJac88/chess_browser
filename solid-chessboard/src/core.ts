/**
 * Headless core: chess types, FEN and square utilities only. Contains no
 * component code, no DOM access and no solid-js dependency, so hosts can
 * consume it in pure-logic modules and node tests.
 */
export { read as readFen, write as writeFen } from "./fen";
export { fileOf, isDarkSquare, rankOf, SQUARES, square } from "./squares";
export type * from "./types";
