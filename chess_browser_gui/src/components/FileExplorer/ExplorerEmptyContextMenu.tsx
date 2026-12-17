import type { ActionId } from "../../actions";
import type { ExplorerSortConfig } from "../../commands";
import { DatabaseIcon, DirectoryIcon, PgnFileIcon } from "../icons";
import { ContextMenu } from "../ui/ContextMenu";
import { ExplorerSortMenu } from "./ExplorerSortMenu";

/** Context menu on empty explorer space: create entries, sort, refresh. */
export function ExplorerEmptyContextMenu(props: {
	x: number;
	y: number;
	sortConfig: ExplorerSortConfig;
	dispatch: (id: ActionId) => void;
	onClose: () => void;
}) {
	return (
		<ContextMenu x={props.x} y={props.y} onClose={props.onClose}>
			<button
				type="button"
				class="context-menu__item"
				onClick={() => props.dispatch("explorer.new-database")}
			>
				<span class="context-menu__item-icon">
					<DatabaseIcon size={14} />
				</span>
				<span class="context-menu__item-label">New database…</span>
			</button>
			<button
				type="button"
				class="context-menu__item"
				onClick={() => props.dispatch("explorer.new-pgn-database")}
			>
				<span class="context-menu__item-icon">
					<PgnFileIcon size={14} />
				</span>
				<span class="context-menu__item-label">New PGN database…</span>
			</button>
			<button
				type="button"
				class="context-menu__item"
				onClick={() => props.dispatch("explorer.new-folder")}
			>
				<span class="context-menu__item-icon">
					<DirectoryIcon size={14} />
				</span>
				<span class="context-menu__item-label">New folder…</span>
			</button>
			<div class="context-menu__separator" />
			<ExplorerSortMenu
				sortConfig={props.sortConfig}
				onRefresh={() => props.dispatch("explorer.refresh")}
				onSortBy={(sortBy) =>
					props.dispatch(
						`explorer.sort-by-${sortBy}` as
							| "explorer.sort-by-name"
							| "explorer.sort-by-type"
							| "explorer.sort-by-size"
							| "explorer.sort-by-mtime",
					)
				}
				onDirection={(dir) =>
					props.dispatch(
						dir === "asc"
							? "explorer.sort-ascending"
							: "explorer.sort-descending",
					)
				}
			/>
		</ContextMenu>
	);
}
