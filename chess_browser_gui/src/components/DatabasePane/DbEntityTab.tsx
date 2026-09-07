import { Show } from "solid-js";
import type { EntityEntry } from "../../commands";
import { LoadingState } from "../ui/LoadingState";
import { EntityList } from "./EntityList";

interface DbEntityTabProps {
	active: boolean;
	loading: boolean;
	entries: EntityEntry[];
	onActivate: (entry: EntityEntry) => void;
	emptyMessage: string;
	countLabel: string;
	showYears?: boolean;
	loadingLabel: string;
}

/** One entity tab panel (players/events): spinner until the lazy list
 * load completes, then the entity table. */
export function DbEntityTab(props: DbEntityTabProps) {
	return (
		<div
			class="database-pane__tab-content"
			classList={{
				"database-pane__tab-content--active": props.active,
			}}
		>
			<Show
				when={props.loading}
				fallback={
					<EntityList
						entries={props.entries}
						onActivate={props.onActivate}
						emptyMessage={props.emptyMessage}
						showYears={props.showYears}
						countLabel={props.countLabel}
					/>
				}
			>
				<LoadingState label={props.loadingLabel} />
			</Show>
		</div>
	);
}
