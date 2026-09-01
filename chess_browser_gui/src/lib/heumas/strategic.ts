import type { Square } from "solid-chessboard/core";
import { pstDelta } from "../chess/pst";
import type { HeumasHeuristic, HeumasMove, HeumasRankContext } from "./types";
import { isCapture, pieceValue } from "./util";

/** Engine intel for one root move, produced by the `reply_moves` command. */
export interface MoveIntel {
	gives_check: boolean;
	threat_after: number;
	replies: Record<string, string[]>;
}

/** All root moves of one position plus its standing material threat. */
export interface ReplyMoves {
	threat: number;
	moves: Record<string, MoveIntel>;
}

/**
 * Synchronous access to prefetched engine intel. Returns undefined for
 * positions that were never prefetched (or races the prefetch); scorers
 * degrade to their static terms in that case.
 */
export type ReplyLookup = (fen: string) => ReplyMoves | undefined;

const CHECK_BONUS = 45;
const PROMOTION_BONUS = 800;
const SHIELD_PENALTY = 30;

const KINGSHIELD_FILES = ["f", "g", "h"];
const QUEENSHIELD_FILES = ["a", "b", "c"];

function shieldFilePenalty(
	castlingField: string,
	color: "white" | "black",
	orig: Square,
): boolean {
	const rights =
		color === "white"
			? { kingside: "K", queenside: "Q" }
			: { kingside: "k", queenside: "q" };
	const homeRank = color === "white" ? "1" : "7";
	return (
		(castlingField.includes(rights.kingside) &&
			KINGSHIELD_FILES.includes(orig[0]) &&
			orig[1] === homeRank) ||
		(castlingField.includes(rights.queenside) &&
			QUEENSHIELD_FILES.includes(orig[0]) &&
			orig[1] === homeRank)
	);
}

/**
 * Strategic scorer: material (MVV-LVA) and piece-square tables always; check
 * bonus, static-exchange loss and the pawn-shield penalty when applicable.
 * Engine intel comes from the host's prefetched reply cache; without it the
 * scorer falls back to the static terms, which alone already prefer Nf3 over
 * the f2-f3 pawn push from the initial position.
 *
 * The threat delta is the safety term: `threat` is the material the opponent
 * can win right now, `threat_after` the same measure after the candidate —
 * moves that dissolve a standing threat gain, moves that leave it (or walk a
 * defender away) do not. It weighs 1:1 against the point scale above, so
 * never losing material dominates positional preferences.
 */
export function createStrategicHeuristic(
	replies: ReplyLookup = () => undefined,
): HeumasHeuristic {
	return {
		id: "strategic",
		score(context: HeumasRankContext, move: HeumasMove): number {
			const { board, fen } = context;
			const mover = board[move.orig];
			if (!mover) return 0;
			let value = pstDelta(mover.role, move.orig, move.dest, mover.color);
			if (isCapture(board, move.orig, move.dest)) {
				const victim = board[move.dest];
				value +=
					(victim ? pieceValue(victim.role) : pieceValue("pawn")) * 10 -
					pieceValue(mover.role);
			}
			if (
				mover.role === "pawn" &&
				move.dest[1] === (mover.color === "white" ? "8" : "1")
			) {
				value += PROMOTION_BONUS;
			}
			const castlingField = fen.split(" ")[2] ?? "";
			if (
				mover.role === "pawn" &&
				shieldFilePenalty(castlingField, mover.color, move.orig)
			) {
				value -= SHIELD_PENALTY;
			}
			const intel = replies(fen);
			const moveIntel = intel?.moves[move.orig + move.dest];
			if (intel && moveIntel) {
				value += intel.threat - moveIntel.threat_after;
				if (moveIntel.gives_check) value += CHECK_BONUS;
			}
			return value;
		},
	};
}
