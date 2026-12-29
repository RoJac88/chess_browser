import { Show } from "solid-js";
import {
	AnalyzeIcon,
	ClipboardPlusIcon,
	CopyIcon,
	CrosstableIcon,
	DatabaseExportIcon,
	DeleteIcon,
	MoveIcon,
	OpenGameIcon,
	PasteIcon,
} from "../icons";
import {
	ContextMenu,
	ContextMenuItem,
	ContextMenuSeparator,
} from "../ui/ContextMenu";

interface DbGamesContextMenuProps {
	menu: { x: number; y: number };
	/** Number of games the items act on (the selection). */
	count: number;
	/** The single right-clicked game is soft-deleted and cannot be opened. */
	deleted: boolean;
	/** Writable database (not ChessBase): paste, analyze and delete. */
	writable: boolean;
	/** The pane shows the app clipboard rather than a database file. */
	isAppClipboard: boolean;
	/** Every selected game is soft-deleted: delete turns into restore. */
	restoreMode: boolean;
	canAnalyze: boolean;
	busy: boolean;
	onOpen: () => void;
	onCrosstable: () => void;
	onCopy: () => void;
	onAppend: () => void;
	onMoveToSystem: () => void;
	onPaste: () => void;
	onExport: () => void;
	onAnalyze: () => void;
	onDelete: () => void;
	onClose: () => void;
}

/** Right-click menu on one game or on a multi-game selection. */
export function DbGamesContextMenu(props: DbGamesContextMenuProps) {
	/** Closes the menu, then runs the item's action. */
	const run = (action: () => void) => () => {
		props.onClose();
		action();
	};
	/** "Delete" or "Delete (3)", like the explorer's batch items. */
	const counted = (label: string) =>
		props.count > 1 ? `${label} (${props.count})` : label;

	return (
		<ContextMenu x={props.menu.x} y={props.menu.y} onClose={props.onClose}>
			<Show when={props.count === 1}>
				<ContextMenuItem
					icon={OpenGameIcon}
					label="Open"
					disabled={props.deleted}
					onSelect={run(props.onOpen)}
				/>
				<ContextMenuItem
					icon={CrosstableIcon}
					label="Crosstable"
					disabled={props.deleted}
					onSelect={run(props.onCrosstable)}
				/>
				<ContextMenuSeparator />
			</Show>
			<Show
				when={props.isAppClipboard}
				fallback={
					<>
						<ContextMenuItem
							icon={CopyIcon}
							label={counted("Copy")}
							onSelect={run(props.onCopy)}
						/>
						<ContextMenuItem
							icon={ClipboardPlusIcon}
							label={counted("Append to app clipboard")}
							onSelect={run(props.onAppend)}
						/>
						<Show when={props.writable}>
							<ContextMenuItem
								icon={PasteIcon}
								label="Paste"
								onSelect={run(props.onPaste)}
							/>
						</Show>
					</>
				}
			>
				<ContextMenuItem
					icon={MoveIcon}
					label={counted("Move to system clipboard")}
					disabled={props.busy}
					onSelect={run(props.onMoveToSystem)}
				/>
			</Show>
			<ContextMenuSeparator />
			<ContextMenuItem
				icon={DatabaseExportIcon}
				label={counted("Export…")}
				onSelect={run(props.onExport)}
			/>
			<Show when={props.writable}>
				<ContextMenuItem
					icon={AnalyzeIcon}
					label={counted("Analyze…")}
					disabled={!props.canAnalyze}
					onSelect={run(props.onAnalyze)}
				/>
				<ContextMenuSeparator />
				<ContextMenuItem
					icon={DeleteIcon}
					label={counted(props.restoreMode ? "Restore" : "Delete")}
					disabled={props.busy}
					onSelect={run(props.onDelete)}
				/>
			</Show>
		</ContextMenu>
	);
}
