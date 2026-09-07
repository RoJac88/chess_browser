import { afterEach, describe, expect, it } from "vitest";
import {
	lookupReplies,
	prefetchReplies,
	setReplyMovesInvoker,
} from "./replyCache";

afterEach(() => {
	setReplyMovesInvoker(undefined);
});

function flush(): Promise<void> {
	return new Promise((resolve) => setTimeout(resolve, 0));
}

describe("replyCache", () => {
	it("caches prefetched positions and dedups concurrent requests", async () => {
		let calls = 0;
		const intel = {
			threat: 0,
			moves: { e2e4: { gives_check: false, threat_after: 0, replies: {} } },
		};
		setReplyMovesInvoker((fen) => {
			calls += 1;
			expect(fen).toBe("FEN-A");
			return Promise.resolve(intel);
		});
		prefetchReplies("FEN-A");
		prefetchReplies("FEN-A");
		await flush();
		expect(calls).toBe(1);
		expect(lookupReplies("FEN-A")).toEqual(intel);
	});

	it("keeps the cache usable when a prefetch fails", async () => {
		setReplyMovesInvoker(() => Promise.reject(new Error("offline")));
		prefetchReplies("FEN-B");
		await flush();
		expect(lookupReplies("FEN-B")).toBeUndefined();
	});

	it("evicts the oldest positions beyond the cache bound", async () => {
		setReplyMovesInvoker(() => Promise.resolve({ threat: 0, moves: {} }));
		for (let i = 0; i < 33; i++) {
			prefetchReplies(`FEN-${i}`);
		}
		await flush();
		expect(lookupReplies("FEN-0")).toBeUndefined();
		expect(lookupReplies("FEN-32")).toEqual({ threat: 0, moves: {} });
	});
});
