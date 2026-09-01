import { invoke } from "@tauri-apps/api/core";
import type { ReplyMoves } from "./strategic";

type Invoker = (cmd: string, args: Record<string, unknown>) => Promise<unknown>;

let invoker: Invoker = (cmd, args) => invoke(cmd, args);

const MAX_ENTRIES = 32;
const cache = new Map<string, ReplyMoves>();
const inflight = new Set<string>();

/** Test seam: override the Tauri invoke used for `reply_moves` prefetches. */
export function setReplyMovesInvoker(override: Invoker | undefined): void {
	invoker = override ?? ((cmd, args) => invoke(cmd, args));
}

/**
 * Fire-and-forget prefetch of the engine intel for one position. Failures are
 * swallowed — scorers degrade to their static terms when the cache is cold.
 */
export function prefetchReplies(fen: string): void {
	if (cache.has(fen) || inflight.has(fen)) return;
	inflight.add(fen);
	invoker("reply_moves", { fen })
		.then((payload) => {
			cache.delete(fen);
			cache.set(fen, payload as ReplyMoves);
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
