import { createRoot } from "solid-js";
import { describe, expect, it } from "vitest";
import type { GameViewData, PositionInfoDto } from "../commands";
import { INITIAL_FEN } from "../lib/chess/fen";
import { createGameStore } from "./gameStore";

const FEN_960 = "rkbrnnqb/pppppppp/8/8/8/8/PPPPPPPP/RKBRNNQB w KQkq - 0 1";
const FEN_SCANDI =
	"rnbqkbnr/ppp1pppp/8/3p4/4P3/8/PPPP1PPP/RNBQKBNR w KQkq d6 0 2";

function emptyTree(fen: string) {
	return {
		fen,
		turn_color: "white" as const,
		is_check: false,
		is_checkmate: false,
		legal_moves: {},
		san: "",
		uci: "",
		nags: [],
		comment: null,
		tags: [],
		children: [],
	};
}

function draft(customTags: [string, string][] = []): GameViewData {
	return {
		game_id: 0,
		initial_fen: INITIAL_FEN,
		initial_comment: null,
		initial_tags: [],
		tree: emptyTree(INITIAL_FEN),
		tags: {
			white: "",
			black: "",
			white_elo: null,
			black_elo: null,
			event: "",
			site: "",
			date: "????.??.??",
			round: "",
			result: "*",
			custom_tags: customTags,
		},
		clock_tag: "clk",
		has_eval_tags: false,
	};
}

function info(fen: string, is_chess960_start: boolean): PositionInfoDto {
	return {
		fen,
		turn_color: "white",
		is_check: false,
		is_checkmate: false,
		legal_moves: {},
		is_chess960_start,
	};
}

describe("setInitialPosition Variant tag", () => {
	it("adds an editable Variant Chess960 tag for a 960 start", () => {
		createRoot((dispose) => {
			const store = createGameStore();
			store.setGameData(draft());
			store.setInitialPosition(FEN_960, info(FEN_960, true));
			const data = store.gameData();
			expect(data?.initial_fen).toBe(FEN_960);
			expect(data?.tags.custom_tags).toEqual([["Variant", "Chess960"]]);
			dispose();
		});
	});

	it("never duplicates the Variant tag on repeated setups", () => {
		createRoot((dispose) => {
			const store = createGameStore();
			store.setGameData(draft());
			store.setInitialPosition(FEN_960, info(FEN_960, true));
			store.setInitialPosition(FEN_960, info(FEN_960, true));
			expect(store.gameData()?.tags.custom_tags).toEqual([
				["Variant", "Chess960"],
			]);
			dispose();
		});
	});

	it("removes the auto-added tag when leaving for a non-960 position", () => {
		createRoot((dispose) => {
			const store = createGameStore();
			store.setGameData(draft([["Variant", "Chess960"]]));
			store.setInitialPosition(FEN_SCANDI, info(FEN_SCANDI, false));
			expect(store.gameData()?.tags.custom_tags).toEqual([]);
			dispose();
		});
	});

	it("suppresses the tag on the standard start", () => {
		createRoot((dispose) => {
			const store = createGameStore();
			store.setGameData(draft([["Variant", "Chess960"]]));
			// The backend reports the standard start as a 960 start; the
			// draft must not carry a Variant header for it (no FEN/SetUp).
			store.setInitialPosition(INITIAL_FEN, info(INITIAL_FEN, true));
			expect(store.gameData()?.tags.custom_tags).toEqual([]);
			dispose();
		});
	});

	it("leaves other Variant values alone unless a 960 start is set", () => {
		createRoot((dispose) => {
			const store = createGameStore();
			store.setGameData(draft([["Variant", "Crazyhouse"]]));
			store.setInitialPosition(FEN_SCANDI, info(FEN_SCANDI, false));
			expect(store.gameData()?.tags.custom_tags).toEqual([
				["Variant", "Crazyhouse"],
			]);
			store.setInitialPosition(FEN_960, info(FEN_960, true));
			expect(store.gameData()?.tags.custom_tags).toEqual([
				["Variant", "Chess960"],
			]);
			dispose();
		});
	});

	it("keeps unrelated custom tags while syncing Variant", () => {
		createRoot((dispose) => {
			const store = createGameStore();
			store.setGameData(draft([["TimeControl", "300+2"]]));
			store.setInitialPosition(FEN_960, info(FEN_960, true));
			expect(store.gameData()?.tags.custom_tags).toEqual([
				["TimeControl", "300+2"],
				["Variant", "Chess960"],
			]);
			dispose();
		});
	});
});
