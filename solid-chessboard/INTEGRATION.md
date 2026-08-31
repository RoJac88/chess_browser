# Integrating a real Heumas suggester

Heumas mode consumes one host-provided function:

```ts
type HeumasSuggester = (
	query: HeumasQuery,                      // { kind: "piece" | "square"; square }
	context: { fen: string; turnColor: Color },
) => HeumasSuggestion[];                   // ranked best-first; empty = no-op
```

The component holds no rules and no engine: it classifies the press, calls
`suggest`, and applies/emits the returned suggestion as a move intent. Swapping
the Phase 5 mock (`createMockSuggester`) for the real engine requires **no
changes to this package** — only a new `heumas.suggest` passed in from outside:

```tsx
<Board
	config={{
		fen,
		inputMode: "heumas",
		heumas: { suggest: engineSuggester, maxSuggestions: 5 },
	}}
/>
```

## The sync contract, and two ways to satisfy it

The gesture machine applies suggestions **synchronously** (a tap plays
`suggestions[0]` immediately), so the suggester must return an array, not a
`Promise`. Two supported patterns for backing it with `chess_browser_core`:

### Option A — WASM (recommended)

Compile `chess_browser_core` to WebAssembly (wasm-pack) and call it directly:

```ts
import init, { heumas_suggest } from "chess_browser_core_wasm";
import type { HeumasSuggester } from "solid-chessboard";

await init();

export const engineSuggester: HeumasSuggester = (query, context) =>
	heumas_suggest(query, context.fen, context.turnColor) as HeumasSuggestion[];
```

Synchronous by construction; latency is a Rust function call. This is the
best fit for the contract.

### Option B — Tauri command with prefetch

```ts
import { invoke } from "@tauri-apps/api/core";
import type { HeumasSuggester, HeumasSuggestion } from "solid-chessboard";

let cache: { fen: string; results: HeumasSuggestion[] } | null = null;

// Warm the cache whenever the position changes (host store effect):
export async function prefetchSuggestions(fen: string, turnColor: string) {
	const results = await invoke<HeumasSuggestion[]>("heumas_suggest", {
		fen,
		turnColor,
	});
	cache = { fen, results };
}

export const engineSuggester: HeumasSuggester = (query, context) => {
	if (cache?.fen === context.fen) return rankForQuery(cache.results, query);
	return []; // cache miss: no-op gesture rather than a wrong suggestion
};
```

The cache is keyed by FEN, so a stale entry can never suggest for the wrong
position; a cache miss degrades to the contract's "empty = no-op" behavior.

## Rust side (`chess_browser_core`)

Sketch of the command using shakmaty:

```rust
use shakmaty::{Chess, Position, FromSetup, Square, Role};
use shakmaty::fen::Fen;

#[derive(serde::Deserialize)]
pub struct HeumasQuery { kind: String, square: String }

#[derive(serde::Serialize)]
pub struct HeumasSuggestion { orig: String, dest: String }

#[tauri::command]
pub fn heumas_suggest(
	query: HeumasQuery,
	fen: String,
	turn_color: String,
) -> Vec<HeumasSuggestion> {
	let pos = Chess::from_setup(Fen::from_ascii(fen.as_bytes()).unwrap().into_setup(None))
		.unwrap();
	let mover = pos.turn();
	let mut moves: Vec<_> = pos.legal_moves().into_iter().collect();

	moves.retain(|m| match query.kind.as_str() {
		"piece" => m.from() == Square::from_ascii(query.square.as_bytes()).unwrap(),
		_ => m.to() == Square::from_ascii(query.square.as_bytes()).unwrap(),
	});

	// Rank: captures first, then quiet moves; stable within groups.
	moves.sort_by_key(|m| (!pos.board().color_at(m.to()).is_some(), u8::from(m.from()), u8::from(m.to())));
	moves.truncate(5); // mirror heumas.maxSuggestions

	moves
		.into_iter()
		.map(|m| HeumasSuggestion {
			orig: m.from().to_string(),
			dest: m.to().to_string(),
		})
		.collect()
}
```

Ranking guidance (mirrors the mock, engine-strength optional): captures first,
then quiet moves; keep ordering deterministic within groups so cycling feels
stable. `check`-aware ranking can be added later — the contract only requires
"best-first, empty = no-op".

## Checklist

- [ ] `heumas.suggest` returns an array synchronously (cache or WASM).
- [ ] Empty array on cache miss / no suggestions — never throw.
- [ ] Suggestions are UCI-style `orig`/`dest` squares (`"e2"`, `"e4"`).
- [ ] `movable.dests` still supplied by the host (press classification uses it).
- [ ] Promotion: the suggester may return a pawn-to-last-rank suggestion; the
      component routes it to `events.promotion` instead of `events.move`.
