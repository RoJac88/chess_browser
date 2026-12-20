import { Show } from "solid-js";
import type { FileProperties, MaintenanceTaskKind } from "../../commands";
import { openTasksTab } from "../../stores/tasksStore";
import { FileEntryIcon } from "../FileEntryIcon";
import { Button } from "../ui/Button";
import { StatusMessage } from "../ui/StatusMessage";

export function PropertiesMaintenance(props: {
	p: FileProperties;
	busy: boolean;
	activeLabel: string | null;
	hasActiveTask: (kind: MaintenanceTaskKind) => boolean;
	startTask: (kind: MaintenanceTaskKind) => void;
	pendingWorkLabel: string | null;
	canCompact: boolean;
}) {
	return (
		<section class="properties-dialog__collection properties-dialog__collection--full">
			<div
				class="properties-dialog__collection-header"
				data-entry-type="database"
			>
				<div>
					<h3>Maintenance</h3>
					<p>Integrity checks and optimization — each runs in the background</p>
				</div>
				<FileEntryIcon type="database" />
			</div>
			<Show when={props.busy}>
				<StatusMessage variant="info" class="status-message--inline">
					{props.activeLabel} Progress and results are in the{" "}
					<button type="button" class="link-button" onClick={openTasksTab}>
						Tasks tab
					</button>
					. It is safe to close this dialog.
				</StatusMessage>
			</Show>
			<Show when={props.pendingWorkLabel}>
				{(label) => (
					<p class="properties-dialog__maintenance-note">{label()}</p>
				)}
			</Show>
			<div class="properties-dialog__collection-footer properties-dialog__actions">
				<Button onClick={() => props.startTask("verify")} disabled={props.busy}>
					{props.hasActiveTask("verify") ? "Verifying…" : "Verify"}
				</Button>
				<Button
					onClick={() => props.startTask("verify-deep")}
					disabled={props.busy}
					title="Reads every game record; may take a while on large databases"
				>
					{props.hasActiveTask("verify-deep")
						? "Deep verifying…"
						: "Verify (deep)"}
				</Button>
				<Button
					onClick={() => props.startTask("compact")}
					disabled={props.busy || !props.canCompact}
					title={
						props.busy
							? undefined
							: props.canCompact
								? undefined
								: "Available when updates are pending or indexes span many segments"
					}
				>
					{props.hasActiveTask("compact") ? "Compacting…" : "Compact"}
				</Button>
				<Button
					onClick={() => props.startTask("vacuum")}
					disabled={props.busy}
					title="Reclaims space left behind by edited and deleted games"
				>
					{props.hasActiveTask("vacuum") ? "Vacuuming…" : "Vacuum"}
				</Button>
				<Show when={!props.p.formatCurrent}>
					<Button
						variant="primary"
						onClick={() => props.startTask("migrate")}
						disabled={props.busy}
					>
						{props.hasActiveTask("migrate")
							? "Upgrading format…"
							: "Upgrade format"}
					</Button>
				</Show>
			</div>
		</section>
	);
}
