import type { GameTagsView } from "../../../commands";
import { setCurrentWindowTitle } from "../../../webview";

/** Builds the window title "White - Black, Event (Year)" (falls back to
 * the game id when the tags carry no names). */
export function buildGameWindowTitle(
	tags: GameTagsView,
	gameId: number,
): string {
	const white = tags.white.trim();
	const black = tags.black.trim();
	const event = tags.event.trim();
	const year = tags.date.match(/^(\d{4})\./)?.[1] ?? "";

	const players = white && black ? `${white} - ${black}` : white || black;
	const title =
		[players, event].filter(Boolean).join(", ") + (year ? ` (${year})` : "");
	return title || `Game #${gameId}`;
}

export async function refreshWindowTitle(tags: GameTagsView, gameId: number) {
	await setCurrentWindowTitle(buildGameWindowTitle(tags, gameId));
}
