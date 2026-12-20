import { Show } from "solid-js";
import {
	ClearFilterIcon,
	DatabaseImportIcon,
	EraserIcon,
	FilterIcon,
	InfoIcon,
	NewGameIcon,
	PasteIcon,
	TrackersIcon,
} from "../icons";
import {
	ContextMenu,
	ContextMenuItem,
	ContextMenuSeparator,
} from "../ui/ContextMenu";

interface DbEmptyContextMenuProps {
	menu: { x: number; y: number };
	/** Writable database (not ChessBase): new game, paste and import. */
	writable: boolean;
	/** The pane shows the app clipboard rather than a database file. */
	isAppClipboard: boolean;
	/** CBDB with soft-deleted games to purge. */
	canPurge: boolean;
	canTrack: boolean;
	totalCount: number;
	filterActive: boolean;
	onNewGame: () => void;
	onPaste: () => void;
	onSelectAll: () => void;
	onFilter: () => void;
	onClearFilter: () => void;
	onImport: () => void;
	onPurge: () => void;
	onTrackers: () => void;
	onClearAppClipboard: () => void;
	onProperties: () => void;
	onClose: () => void;
}

/** Right-click menu on the empty table area: database-level actions. */
export function DbEmptyContextMenu(props: DbEmptyContextMenuProps) {
	/** Closes the menu, then runs the item's action. */
	const run = (action: () => void) => () => {
		props.onClose();
		action();
	};

	return (
		<ContextMenu x={props.menu.x} y={props.menu.y} onClose={props.onClose}>
			<Show when={props.writable}>
				<ContextMenuItem
					icon={NewGameIcon}
					label="New game"
					onSelect={run(props.onNewGame)}
				/>
				<Show when={!props.isAppClipboard}>
					<ContextMenuItem
						icon={PasteIcon}
						label="Paste"
						onSelect={run(props.onPaste)}
					/>
				</Show>
				<ContextMenuSeparator />
			</Show>
			<ContextMenuItem
				icon={FilterIcon}
				label="Filter…"
				onSelect={run(props.onFilter)}
			/>
			<Show when={props.filterActive}>
				<ContextMenuItem
					icon={ClearFilterIcon}
					label="Clear filter"
					onSelect={run(props.onClearFilter)}
				/>
			</Show>
			<ContextMenuItem
				label="Select all"
				disabled={props.totalCount === 0}
				onSelect={run(props.onSelectAll)}
			/>
			<Show
				when={
					props.writable ||
					props.canPurge ||
					props.canTrack ||
					props.isAppClipboard
				}
			>
				<ContextMenuSeparator />
			</Show>
			<Show when={props.writable}>
				<ContextMenuItem
					icon={DatabaseImportIcon}
					label="Import databases…"
					onSelect={run(props.onImport)}
				/>
			</Show>
			<Show when={props.canPurge}>
				<ContextMenuItem
					icon={EraserIcon}
					label="Remove deleted games"
					onSelect={run(props.onPurge)}
				/>
			</Show>
			<Show when={props.canTrack}>
				<ContextMenuItem
					icon={TrackersIcon}
					label="Trackers…"
					onSelect={run(props.onTrackers)}
				/>
			</Show>
			<Show when={props.isAppClipboard}>
				<ContextMenuItem
					icon={EraserIcon}
					label="Clear app clipboard"
					disabled={props.totalCount === 0}
					onSelect={run(props.onClearAppClipboard)}
				/>
			</Show>
			<ContextMenuSeparator />
			<ContextMenuItem
				icon={InfoIcon}
				label="Database properties"
				onSelect={run(props.onProperties)}
			/>
		</ContextMenu>
	);
}
