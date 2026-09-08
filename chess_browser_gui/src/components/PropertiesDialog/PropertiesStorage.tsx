import { Show } from "solid-js";
import type { DeepChecks, FileProperties } from "../../commands";
import { FileEntryIcon } from "../FileEntryIcon";
import { StorageBreakdown } from "../StorageBreakdown";
import { Skeleton } from "../ui/Skeleton";

export function PropertiesStorageSection(props: {
	p: FileProperties;
	deep: DeepChecks | null;
	deepCompression: DeepChecks["compression"] | null;
}) {
	return (
		<Show when={props.p.storage.length > 0}>
			<section class="properties-dialog__collection properties-dialog__collection--full">
				<div
					class="properties-dialog__collection-header"
					data-entry-type="database"
				>
					<div>
						<h3>Storage</h3>
						<p>
							How this database uses disk space and how much compression saves
						</p>
					</div>
					<FileEntryIcon type="database" />
				</div>
				<div class="properties-dialog__collection-body">
					<StorageBreakdown
						entries={props.p.storage}
						compression={props.deepCompression}
					/>
					<Show when={props.deep === null}>
						<Skeleton
							class="properties-dialog__deep-skeleton"
							title="Measuring compression — scans every game record"
						/>
					</Show>
				</div>
				<Show when={props.p.components.length > 0}>
					<div class="properties-dialog__collection-footer">
						Components:{" "}
						{props.p.components
							.map((c) => `${c.name} v${c.version}`)
							.join(" · ")}
					</div>
				</Show>
			</section>
		</Show>
	);
}
