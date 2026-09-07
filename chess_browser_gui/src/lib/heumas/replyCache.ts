import { replyMoves } from "../../commands";
import type { ReplyMoves } from "./strategic";

/** Test seam: the typed `replyMoves` command wrapper (see commands.ts). */
type Invoker = (fen: string) => Promise<ReplyMoves>;

let invoker: Invoker = (fen) => replyMoves(fen);

const MAX_ENTRIES = 32;
const cache = new Map<string, ReplyMoves>();
const inflight = new Set<string>();

/** Test seam: override the `replyMoves` wrapper used for prefetches. */
export function setReplyMovesInvoker(override: Invoker | undefined): void {
	invoker = override ?? ((fen) => replyMoves(fen));
}

/**
 * Fire-and-forget prefetch of the engine intel for one position. Failures are
 * swallowed — scorers degrade to their static terms when the cache is cold.
 */
export function prefetchReplies(fen: string): void {
	if (cache.has(fen) || inflight.has(fen)) return;
	inflight.add(fen);
	invoker(fen)
		.then((payload) => {
			cache.delete(fen);
			cache.set(fen, payload);
			while (cache.size > MAX_ENTRIES) {
				const oldest = cache.keys().next().value;
				if (oldest === undefined) break;
				cache.delete(oldest);
			}
		})
		.catch(() => {
			// Keep the static terms usable; the next position change retries.
		})
		.finally(() => {
			inflight.delete(fen);
		});
}

/** Synchronous cache read for the suggester; undefined when not prefetched. */
export function lookupReplies(fen: string): ReplyMoves | undefined {
	return cache.get(fen);
}
