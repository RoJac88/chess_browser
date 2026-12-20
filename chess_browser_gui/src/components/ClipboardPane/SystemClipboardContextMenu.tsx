import { Show } from "solid-js";
import {
	DeleteIcon,
	MoveIcon,
	NewGameIcon,
	OpenGameIcon,
	RefreshIcon,
} from "../icons";
import {
	ContextMenu,
	ContextMenuItem,
	ContextMenuSeparator,
} from "../ui/ContextMenu";

interface SystemClipboardContextMenuProps {
	menu: { x: number; y: number };
	/** Games the items act on: 0 on the empty area, else the selection. */
	count: number;
	totalCount: number;
	busy: boolean;
	onOpen: () => void;
	onMove: () => void;
	onDelete: () => void;
	onNewGame: () => void;
	onSelectAll: () => void;
	onRefresh: () => void;
	onClose: () => void;
}

/** Right-click menu of the system clipboard tab: game items on a game or
 * selection, clipboard items on the empty area. */
export function SystemClipboardContextMenu(
	props: SystemClipboardContextMenuProps,
) {
	/** Closes the menu, then runs the item's action. */
	const run = (action: () => void) => () => {
		props.onClose();
		action();
	};
	/** "Delete" or "Delete (3)", like the database pane's batch items. */
	const counted = (label: string) =>
		props.count > 1 ? `${label} (${props.count})` : label;

	return (
		<ContextMenu x={props.menu.x} y={props.menu.y} onClose={props.onClose}>
			<Show
				when={props.count > 0}
				fallback={
					<>
						<ContextMenuItem
							icon={NewGameIcon}
							label="New game"
							onSelect={run(props.onNewGame)}
						/>
						<ContextMenuItem
							label="Select all"
							disabled={props.totalCount === 0}
							onSelect={run(props.onSelectAll)}
						/>
						<ContextMenuSeparator />
						<ContextMenuItem
							icon={RefreshIcon}
							label="Refresh"
							onSelect={run(props.onRefresh)}
						/>
					</>
				}
			>
				<Show when={props.count === 1}>
					<ContextMenuItem
						icon={OpenGameIcon}
						label="Open"
						onSelect={run(props.onOpen)}
					/>
					<ContextMenuSeparator />
				</Show>
				<ContextMenuItem
					icon={MoveIcon}
					label={counted("Move to app clipboard")}
					disabled={props.busy}
					onSelect={run(props.onMove)}
				/>
				<ContextMenuSeparator />
				<ContextMenuItem
					icon={DeleteIcon}
					label={counted("Delete")}
					disabled={props.busy}
					onSelect={run(props.onDelete)}
				/>
			</Show>
		</ContextMenu>
	);
}
