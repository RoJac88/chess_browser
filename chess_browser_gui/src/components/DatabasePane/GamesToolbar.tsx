import { Show } from "solid-js";
import type { ActionId } from "../../actions";
import { toolbarIconSize } from "../../uiPreferences";
import {
	ClearFilterIcon,
	ClipboardPlusIcon,
	CopyIcon,
	DatabaseExportIcon,
	DatabaseImportIcon,
	DeleteIcon,
	EraserIcon,
	FilterIcon,
	InfoIcon,
	MoveIcon,
	NewGameIcon,
	OpenGameIcon,
	PasteIcon,
} from "../icons";
import { IconButton } from "../ui/IconButton";
import { Toolbar, ToolbarSpacer } from "../ui/Toolbar";
import "./GamesToolbar.css";

interface GamesToolbarProps {
	dispatch: (id: ActionId) => void;
	filterOpen: boolean;
	filterActive: boolean;
	selectionCount: number;
	restoreMode: boolean;
	deleting: boolean;
	showFilter?: boolean;
	showCreateGame?: boolean;
	showDelete?: boolean;
	// App clipboard extensions — keep defaults compatible with existing callers
	showCopy?: boolean;
	showAppend?: boolean;
	showPaste?: boolean;
	showImport?: boolean;
	showExport?: boolean;
	showInfo?: boolean;
	showMoveToSystem?: boolean;
	showClearAppClipboard?: boolean;
	moving?: boolean;
	clearing?: boolean;
	totalCount?: number;
	// Temporarily disabled actions (app clipboard filter/info not yet wired)
	filterDisabled?: boolean;
	infoDisabled?: boolean;
	deleteActionId?: ActionId;
}

export function GamesToolbar(props: GamesToolbarProps) {
	return (
		<Toolbar class="games-toolbar">
			<div class="games-toolbar__actions">
				<Show when={props.showCreateGame !== false}>
					<IconButton
						onClick={() => props.dispatch("game.new-game")}
						title="New game"
						aria-label="New game"
					>
						<NewGameIcon size={toolbarIconSize(20)} />
					</IconButton>
				</Show>
				<IconButton
					disabled={props.selectionCount === 0}
					onClick={() => props.dispatch("table.activate")}
					title="Open selected game"
					aria-label="Open selected game"
				>
					<OpenGameIcon size={toolbarIconSize(20)} />
				</IconButton>
				<Show when={props.showFilter !== false}>
					<IconButton
						active={props.filterActive}
						disabled={!!props.filterDisabled}
						onClick={() => props.dispatch("db.toggle-filter")}
						title="Filter games"
						aria-label="Filter games"
						aria-pressed={props.filterOpen}
					>
						<FilterIcon size={toolbarIconSize(20)} />
					</IconButton>
					<IconButton
						active={props.filterActive}
						disabled={!!props.filterDisabled || !props.filterActive}
						onClick={() => props.dispatch("db.clear-filter")}
						title="Clear filters"
						aria-label="Clear filters"
					>
						<ClearFilterIcon size={toolbarIconSize(20)} />
					</IconButton>
				</Show>
				<Show when={props.showCopy !== false}>
					<IconButton
						disabled={props.selectionCount === 0}
						onClick={() => props.dispatch("table.copy")}
						title="Copy selected games"
						aria-label="Copy selected games"
					>
						<CopyIcon size={toolbarIconSize(20)} />
					</IconButton>
				</Show>
				<Show when={props.showAppend !== false}>
					<IconButton
						disabled={props.selectionCount === 0}
						onClick={() => props.dispatch("db.append-to-app-clipboard")}
						title="Append selected games to app clipboard"
						aria-label="Append selected games to app clipboard"
					>
						<ClipboardPlusIcon size={toolbarIconSize(20)} />
					</IconButton>
				</Show>
				<Show when={props.showPaste !== false}>
					<IconButton
						onClick={() => props.dispatch("table.paste")}
						title="Paste games from clipboard"
						aria-label="Paste games from clipboard"
					>
						<PasteIcon size={toolbarIconSize(20)} />
					</IconButton>
				</Show>
				<Show when={props.showMoveToSystem}>
					<IconButton
						disabled={props.selectionCount === 0 || !!props.moving}
						onClick={() => props.dispatch("clipboard.move-games")}
						title="Move selected games to system clipboard"
						aria-label="Move selected games to system clipboard"
					>
						<MoveIcon size={toolbarIconSize(20)} />
					</IconButton>
				</Show>
				<Show when={props.showImport !== false}>
					<IconButton
						onClick={() => props.dispatch("db.import")}
						title="Import databases"
						aria-label="Import databases"
					>
						<DatabaseImportIcon size={toolbarIconSize(20)} />
					</IconButton>
				</Show>
				<Show when={props.showExport !== false}>
					<IconButton
						disabled={props.selectionCount === 0}
						onClick={() => props.dispatch("db.export-selection")}
						title="Export selection"
						aria-label="Export selection"
					>
						<DatabaseExportIcon size={toolbarIconSize(20)} />
					</IconButton>
				</Show>
				<Show when={props.showClearAppClipboard}>
					<IconButton
						disabled={(props.totalCount ?? 0) === 0 || !!props.clearing}
						onClick={() => props.dispatch("clipboard.clear-app-clipboard")}
						title="Clear app clipboard"
						aria-label="Clear app clipboard"
					>
						<EraserIcon size={toolbarIconSize(20)} />
					</IconButton>
				</Show>
				<Show when={props.showDelete !== false}>
					<IconButton
						variant={props.restoreMode ? "success" : "danger"}
						disabled={props.selectionCount === 0 || props.deleting}
						onClick={() =>
							props.dispatch(props.deleteActionId ?? "db.delete-games")
						}
						title={
							props.restoreMode
								? "Restore selected games"
								: props.deleting
									? "Deleting..."
									: "Delete selected games"
						}
						aria-label={
							props.restoreMode
								? "Restore selected games"
								: "Delete selected games"
						}
					>
						<DeleteIcon size={toolbarIconSize(20)} />
						<Show when={props.selectionCount > 0}>
							<span class="games-toolbar__badge">{props.selectionCount}</span>
						</Show>
					</IconButton>
				</Show>
			</div>
			<Show when={props.showInfo !== false}>
				<ToolbarSpacer />
				<div class="games-toolbar__info">
					<IconButton
						disabled={!!props.infoDisabled}
						onClick={() => props.dispatch("db.open-properties")}
						title="Database properties"
						aria-label="Database properties"
					>
						<InfoIcon size={toolbarIconSize(20)} />
					</IconButton>
				</div>
			</Show>
		</Toolbar>
	);
}
