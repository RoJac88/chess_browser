import { Show } from "solid-js";
import type { Task } from "../../commands";
import { taskPercent } from "../../lib/gameAnalysis";
import { LockIcon } from "../icons";
import { Button } from "../ui/Button";
import { ProgressBar } from "../ui/ProgressBar";
import "./AnalysisBanner.css";

/**
 * Status strip shown while an engine analysis holds the game read-only:
 * engine and depth, live progress, and a cancel button.
 */
export function AnalysisBanner(props: {
	task: Task | null;
	applying: boolean;
	onCancel: () => void;
}) {
	const payload = () => {
		const p = props.task?.payload;
		return p?.type === "gameAnalysis" ? p : null;
	};
	const isBatch = () => (payload()?.gameIds.length ?? 0) > 1;
	const status = () => {
		const task = props.task;
		if (props.applying || !task) return "Applying the analysis…";
		if (task.status === "queued") return "Waiting for another analysis…";
		if (task.status === "cancelling") return "Cancelling…";
		return task.progress?.message ?? "Starting engine…";
	};
	const percent = () => (props.task ? taskPercent(props.task) : null);

	return (
		<div class="analysis-banner" role="status" aria-live="polite">
			<LockIcon size={12} class="analysis-banner__icon" />
			<div class="analysis-banner__text">
				<span class="analysis-banner__title">
					Engine analysis in progress — read-only
				</span>
				<span class="analysis-banner__detail">
					<Show when={payload()}>
						{(p) => (
							<>
								{p().engineName} · depth {p().depth}
								{isBatch() ? ` · batch of ${p().gameIds.length} games` : ""}
								{" · "}
							</>
						)}
					</Show>
					{status()}
				</span>
			</div>
			<div class="analysis-banner__progress">
				<ProgressBar value={percent() ?? undefined} />
			</div>
			<Show when={props.task && props.task.status !== "cancelling"}>
				<Button variant="cancel" onClick={() => props.onCancel()}>
					Cancel
				</Button>
			</Show>
		</div>
	);
}
