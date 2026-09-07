import { commands as gen } from "../bindings";
import { fromRaw, fromResult } from "./error";
import type {
	BoardStateInfo,
	MoveResultDto,
	PositionInfoDto,
	ReplyMoves,
} from "./types";

export function validateMove(fen: string, uci: string): Promise<MoveResultDto> {
	return fromResult(gen.validateMove(fen, uci), { silent: true });
}

/** Validates a FEN (shakmaty rejects illegal positions) and returns the
 * static description needed to seed a game tree root. */
export function positionInfo(fen: string): Promise<PositionInfoDto> {
	return fromResult(gen.positionInfo(fen), { silent: true });
}

/** Per-root-move engine intel (check flag, post-move threat, opponent reply
 * map) for the Heumas suggester's strategic ranking. */
export function replyMoves(fen: string): Promise<ReplyMoves> {
	return fromResult(gen.replyMoves(fen), { silent: true });
}

export function setBoardState(
	label: string,
	title: string,
	fen: string,
): Promise<void> {
	return fromRaw(gen.setBoardState(label, title, fen));
}

export function removeBoardState(label: string): Promise<void> {
	return fromRaw(gen.removeBoardState(label));
}

export function listBoardStates(): Promise<BoardStateInfo[]> {
	return fromRaw(gen.listBoardStates(), { silent: true });
}
