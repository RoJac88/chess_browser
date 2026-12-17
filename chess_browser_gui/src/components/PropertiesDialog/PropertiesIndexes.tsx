import { For, Show } from "solid-js";
import type { FileProperties, MaintenanceTaskKind } from "../../commands";
import { formatBytes } from "../../utils";
import { FileEntryIcon } from "../FileEntryIcon";
import { Badge } from "../ui/Badge";
import { Button } from "../ui/Button";

export function PropertiesIndexes(props: {
	p: FileProperties;
	busy: boolean;
	activeLabel: string | null;
	hasActiveTask: (kind: MaintenanceTaskKind) => boolean;
	startTask: (kind: MaintenanceTaskKind) => void;
}) {
	const hasDatabaseIndexes = () =>
		props.p.entryType === "database" && (props.p.indexes.length ?? 0) > 0;

	const anyIndexDirty = () => props.p.indexes.some((i) => i.dirty) ?? false;

	const filterNote = (indexName: string) => {
		const coverage = props.p.filters.find((f) => f.index === indexName);
		if (!coverage || coverage.totalSegments === 0) return null;
		if (coverage.segmentsWithFilter === coverage.totalSegments) return null;
		return `${coverage.segmentsWithFilter}/${coverage.totalSegments} filtered`;
	};

	const indexStatus = (
		p: FileProperties,
		index: FileProperties["indexes"][number],
	) => {
		if (index.dirty)
			return (
				<Badge variant="warning" class="properties-dialog__badge">
					Needs rebuild
				</Badge>
			);
		if (p.pendingEdits > 0)
			return (
				<Badge variant="warning" class="properties-dialog__badge">
					Updates pending
				</Badge>
			);
		return (
			<Badge variant="success" class="properties-dialog__badge">
				Up to date
			</Badge>
		);
	};

	const indexKindFor = (name: string): MaintenanceTaskKind =>
		name.toLowerCase().includes("mask") ? "build-mask" : "build-positions";

	const indexActionLabel = (i: FileProperties["indexes"][number]) => {
		const kind = indexKindFor(i.name);
		if (props.hasActiveTask(kind)) return "Building…";
		return i.dirty ? "Rebuild" : "Force rebuild";
	};

	return (
		<section class="properties-dialog__collection">
			<div
				class="properties-dialog__collection-header"
				data-entry-type="database"
			>
				<div>
					<h3>Indexes</h3>
					<p>On-disk structures used for search</p>
				</div>
				<FileEntryIcon type="database" />
			</div>
			<Show when={hasDatabaseIndexes()}>
				<div class="properties-dialog__table">
					<For each={props.p.indexes}>
						{(i) => {
							const kind = () => indexKindFor(i.name);
							return (
								<div class="properties-dialog__index-row">
									<div class="properties-dialog__index-main">
										<span class="properties-dialog__index-name" title={i.name}>
											{i.name}
										</span>
										{indexStatus(props.p, i)}
										<span class="properties-dialog__table-size">
											{formatBytes(i.sizeBytes)}
										</span>
										<Button
											size="sm"
											onClick={() => props.startTask(kind())}
											disabled={props.busy}
											title={
												props.busy
													? (props.activeLabel ?? undefined)
													: i.dirty
														? `Rebuild the ${i.name} index from scratch`
														: `Rebuild the ${i.name} index even though it appears up to date`
											}
										>
											{indexActionLabel(i)}
										</Button>
									</div>
									<div class="properties-dialog__index-meta">
										{i.segmentCount}{" "}
										{i.segmentCount === 1 ? "segment" : "segments"}
										<Show when={filterNote(i.name)}>
											{" · "}
											{filterNote(i.name)}
										</Show>
									</div>
								</div>
							);
						}}
					</For>
				</div>
			</Show>
			<div class="properties-dialog__collection-footer properties-dialog__actions">
				<Show
					when={anyIndexDirty()}
					fallback={
						<>
							<span>All indexes up to date</span>
							<Button
								onClick={() => props.startTask("build-indexes")}
								disabled={props.busy}
								title={
									props.busy
										? (props.activeLabel ?? undefined)
										: "Rebuilds both indexes from scratch even though they appear up to date — use when book totals look wrong"
								}
							>
								{props.hasActiveTask("build-indexes")
									? "Building… see Tasks"
									: "Force rebuild indexes"}
							</Button>
						</>
					}
				>
					<Button
						variant="primary"
						onClick={() => props.startTask("reindex")}
						disabled={props.busy}
						title={
							props.busy
								? (props.activeLabel ?? undefined)
								: "Runs in the background with progress and cancel support"
						}
					>
						{props.hasActiveTask("reindex")
							? "Rebuilding… see Tasks"
							: "Rebuild indexes"}
					</Button>
				</Show>
			</div>
		</section>
	);
}
