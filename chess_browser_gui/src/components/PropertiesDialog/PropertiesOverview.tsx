import { Show } from "solid-js";
import type { FileProperties } from "../../commands";
import { formatBytes } from "../../utils";

function formatDate(unixSecs: number): string {
	return new Date(unixSecs * 1000).toLocaleString();
}

export function PropertiesOverview(props: { p: FileProperties }) {
	const typeLabel = () => {
		const t = props.p.entryType;
		if (t === "database") return "Chess Browser Database";
		if (t === "chessbase") return "Chessbase cbh Database";
		return "PGN file";
	};
	const createdAtLabel = () => {
		const d = props.p.createdAt;
		return d !== null ? formatDate(d) : "Unknown";
	};
	return (
		<div class="properties-dialog__overview">
			<div class="properties-dialog__row">
				<span class="properties-dialog__row-label">Name</span>
				<span class="properties-dialog__row-value">{props.p.name}</span>
			</div>
			<div class="properties-dialog__row">
				<span class="properties-dialog__row-label">Type</span>
				<span class="properties-dialog__row-value">{typeLabel()}</span>
			</div>
			<div class="properties-dialog__row">
				<span class="properties-dialog__row-label">Games</span>
				<span class="properties-dialog__row-value">
					{props.p.gameCount.toLocaleString()}
					<Show
						when={props.p.entryType === "database" && props.p.deletedGames > 0}
					>
						{" "}
						<span
							class="properties-dialog__badge properties-dialog__badge--warning"
							title="Soft-deleted games; purge removes them permanently"
						>
							{props.p.deletedGames.toLocaleString()} deleted
						</span>
					</Show>
				</span>
			</div>
			<Show when={props.p.formatVersion !== null}>
				<div class="properties-dialog__row">
					<span class="properties-dialog__row-label">Format</span>
					<span class="properties-dialog__row-value">
						v{props.p.formatVersion}{" "}
						<Show
							when={props.p.entryType === "database"}
							fallback={
								<span
									class="properties-dialog__badge properties-dialog__badge--warning"
									title="ChessBase databases cannot be modified"
								>
									read only
								</span>
							}
						>
							<Show
								when={props.p.formatCurrent}
								fallback={
									<span class="properties-dialog__badge properties-dialog__badge--warning">
										Migration available below
									</span>
								}
							>
								<span class="properties-dialog__badge properties-dialog__badge--success">
									Current
								</span>
							</Show>
						</Show>
					</span>
				</div>
			</Show>
			<div class="properties-dialog__row">
				<span class="properties-dialog__row-label">Created</span>
				<span class="properties-dialog__row-value">{createdAtLabel()}</span>
			</div>
			<div class="properties-dialog__row">
				<span class="properties-dialog__row-label">Size on disk</span>
				<span class="properties-dialog__row-value">
					{formatBytes(props.p.sizeBytes)}
				</span>
			</div>
		</div>
	);
}
