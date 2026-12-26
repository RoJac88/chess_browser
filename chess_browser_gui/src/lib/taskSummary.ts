import type { IngestReport, Task, TrackerRunReport } from "../commands";
import { formatBytes, formatCount } from "./format";

/** Human-readable one-line summary of a finished import's reports. */
export function summarizeIngestReports(reports: IngestReport[]): string {
	let added = 0;
	let restored = 0;
	let skipped = 0;
	let errors = 0;
	for (const report of reports) {
		added += report.gamesAdded;
		restored += report.gamesRestored;
		skipped += report.gamesSkipped;
		errors += report.error ? 1 : report.errors.length;
	}
	const parts: string[] = [`${formatCount(added)} added`];
	if (restored > 0) parts.push(`${formatCount(restored)} restored`);
	if (skipped > 0) parts.push(`${formatCount(skipped)} skipped`);
	if (errors > 0) parts.push(`${formatCount(errors)} error(s)`);
	return parts.join(", ");
}

/**
 * One-line result summary for a finished task, used by completion toasts
 * and the collapsed result line in the Tasks pane.
 */
export function summarizeTaskResult(task: Task): string | undefined {
	if (task.status === "failed") {
		return task.error ?? "The operation failed.";
	}
	if (task.status === "cancelled") {
		return "The operation was cancelled.";
	}
	if (task.status !== "completed" || task.result == null) return undefined;

	const result = task.result;
	switch (task.kind) {
		case "import-pgn":
		case "import-transfer": {
			const reports = result as IngestReport[];
			if (!Array.isArray(reports)) return undefined;
			return summarizeIngestReports(reports);
		}
		case "verify":
			return "Structure checks passed.";
		case "verify-deep": {
			const r = result as { recordsChecked?: number };
			return `All checks passed (${(r.recordsChecked ?? 0).toLocaleString()} records decoded).`;
		}
		case "migrate": {
			const r = result as { migrated?: boolean };
			return r.migrated
				? "Database upgraded to the current format."
				: "Database is already at the current format.";
		}
		case "compact": {
			const r = result as {
				indexes?: { merged: boolean; name: string }[];
				tombstonesCleared?: boolean;
			};
			const merged = (r.indexes ?? []).filter((i) => i.merged);
			if (merged.length === 0) return "Nothing to merge.";
			return `Merged ${merged.map((i) => i.name).join(", ")}.`;
		}
		case "vacuum": {
			const bytes = Number(result);
			if (Number.isNaN(bytes)) return undefined;
			return `Reclaimed ${formatBytes(bytes)} from metadata.db.`;
		}
		case "reindex": {
			const names = result as string[];
			if (!Array.isArray(names) || names.length === 0)
				return "No indexes needed rebuilding.";
			return `Rebuilt ${names.join(", ")}.`;
		}
		case "purge": {
			const count = Number(result);
			if (Number.isNaN(count)) return undefined;
			return count === 0
				? "There were no deleted games."
				: `Removed ${formatCount(count)} deleted games.`;
		}
		case "build-book-cache": {
			const count = Number(result);
			if (Number.isNaN(count)) return undefined;
			return `Book cache ready (${formatCount(count)} games).`;
		}
		case "classify-openings": {
			const count = Number(result);
			if (Number.isNaN(count)) return undefined;
			return `Classified the openings of ${formatCount(count)} games.`;
		}
		case "tracker-run": {
			const report = result as TrackerRunReport;
			const outcome = report.outcome;
			if (outcome === "fresh") return "Tracker was not due.";
			if (outcome === "alreadyRunning") return "Tracker was already running.";
			if (typeof outcome === "object" && outcome !== null && "ran" in outcome) {
				const ran = outcome.ran;
				return `${formatCount(ran.added)} added · ${formatCount(ran.fetched)} fetched${ran.complete ? "" : " · partial"}`;
			}
			return undefined;
		}
		case "engine-analysis":
			return summarizeAnalysisResult(result as AnalysisTaskResult);
		default:
			return undefined;
	}
}

/** Result JSON of an `engine-analysis` task. */
export interface AnalysisTaskResult {
	analyzed: number;
	skipped: number;
	failed: string[];
	/** Per-side accuracy/error line; single-game runs only. */
	summary: string | null;
	/** Why opening notes are missing (no reference index, ...). */
	referenceNote: string | null;
}

export function summarizeAnalysisResult(r: AnalysisTaskResult): string {
	const parts: string[] = [];
	if (r.summary && r.analyzed === 1) parts.push(r.summary);
	else
		parts.push(
			`${formatCount(r.analyzed)} game${r.analyzed === 1 ? "" : "s"} annotated`,
		);
	if (r.skipped > 0) parts.push(`${formatCount(r.skipped)} skipped`);
	if (r.failed?.length > 0)
		parts.push(`${formatCount(r.failed.length)} failed`);
	return parts.join(" · ");
}

/** Formats an elapsed duration like "2h 5min 3s". */
export function formatDuration(ms: number): string {
	let seconds = Math.max(0, Math.round(ms / 1000));
	const hours = Math.floor(seconds / 3600);
	seconds %= 3600;
	const minutes = Math.floor(seconds / 60);
	seconds %= 60;
	const parts: string[] = [];
	if (hours > 0) parts.push(`${hours}h`);
	if (minutes > 0 || hours > 0) parts.push(`${minutes}min`);
	parts.push(`${seconds}s`);
	return parts.join(" ");
}

export function formatTime(unixMs: number): string {
	return new Date(unixMs).toLocaleTimeString();
}
