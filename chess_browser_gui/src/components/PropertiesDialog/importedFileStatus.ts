import type { SourcePresence } from "../../commands";
import { pluralize } from "../../utils";

/** Badge verdict for one imported-file row, derived from ledger presence. */
export type PresenceVerdict =
	| { kind: "success"; label: "Complete"; tooltip: string }
	| { kind: "warning"; label: "Incomplete"; tooltip: string }
	| { kind: "warning"; label: "Partial"; tooltip: string }
	| { kind: "danger"; label: "Missing"; tooltip: string }
	| { kind: "neutral"; label: "not tracked"; tooltip: string };

/**
 * Badge verdict for the ledger presence of one imported file. "Not live"
 * counts as missing — soft-deleted (restorable) games are missing until a
 * reimport restores them. `expected === 0` is vacuously complete.
 *
 * A `partial` source (its last import was cancelled before completion)
 * always shows the "Partial" verdict, checked before every count-derived
 * state: the ledger only counts games that were actually committed, so its
 * counts say nothing about the games the import never reached.
 */
export function presenceVerdict(
	presence: SourcePresence | null,
): PresenceVerdict {
	if (!presence || presence.expected === null) {
		return {
			kind: "neutral",
			label: "not tracked",
			tooltip:
				"Presence not tracked — reimport this file to start tracking its games",
		};
	}
	if (presence.partial) {
		return {
			kind: "warning",
			label: "Partial",
			tooltip:
				"Import was cancelled before completion — some games from this source may be missing. Reimport to finish.",
		};
	}
	const expected = presence.expected;
	const games = pluralize(expected, "game");
	if (presence.live === expected) {
		return {
			kind: "success",
			label: "Complete",
			tooltip: `All ${expected.toLocaleString()} ${games} present`,
		};
	}
	if (presence.live === 0) {
		return {
			kind: "danger",
			label: "Missing",
			tooltip: `All ${expected.toLocaleString()} ${games} missing`,
		};
	}
	const parts = [
		presence.restorable > 0
			? `${presence.restorable.toLocaleString()} deleted`
			: null,
		presence.missing > 0
			? `${presence.missing.toLocaleString()} missing`
			: null,
	]
		.filter(Boolean)
		.join(", ");
	return {
		kind: "warning",
		label: "Incomplete",
		tooltip: `${presence.live.toLocaleString()}/${expected.toLocaleString()} present · ${parts} — reimport to restore`,
	};
}
