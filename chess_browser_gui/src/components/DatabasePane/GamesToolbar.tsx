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
	FilterIcon,
	InfoIcon,
	NewGameIcon,
	OpenGameIcon,
	PasteIcon,
} from "../icons";
import { IconButton } from "../ui/IconButton";
import { Toolbar } from "../ui/Toolbar";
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
}

export function GamesToolbar(props: GamesToolbarProps) {
	return (
		<Toolbar class="games-toolbar">
			<div class="games-toolbar__actions">
				<Show when={props.showFilter !== false}>
					<IconButton
						active={props.filterActive}
						onClick={() => props.dispatch("db.toggle-filter")}
						title="Filter games"
						aria-label="Filter games"
						aria-pressed={props.filterOpen}
					>
						<FilterIcon size={toolbarIconSize(20)} />
					</IconButton>
					<IconButton
						active={props.filterActive}
						disabled={!props.filterActive}
						onClick={() => props.dispatch("db.clear-filter")}
						title="Clear filters"
						aria-label="Clear filters"
					>
						<ClearFilterIcon size={toolbarIconSize(20)} />
					</IconButton>
				</Show>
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
				<IconButton
					disabled={props.selectionCount === 0}
					onClick={() => props.dispatch("table.copy")}
					title="Copy selected games"
					aria-label="Copy selected games"
				>
					<CopyIcon size={toolbarIconSize(20)} />
				</IconButton>
				<IconButton
					disabled={props.selectionCount === 0}
					onClick={() => props.dispatch("db.append-to-app-clipboard")}
					title="Append selected games to app clipboard"
					aria-label="Append selected games to app clipboard"
				>
					<ClipboardPlusIcon size={toolbarIconSize(20)} />
				</IconButton>
				<IconButton
					onClick={() => props.dispatch("table.paste")}
					title="Paste games from clipboard"
					aria-label="Paste games from clipboard"
				>
					<PasteIcon size={toolbarIconSize(20)} />
				</IconButton>
				<IconButton
					onClick={() => props.dispatch("db.import")}
					title="Import databases"
					aria-label="Import databases"
				>
					<DatabaseImportIcon size={toolbarIconSize(20)} />
				</IconButton>
				<IconButton
					disabled={props.selectionCount === 0}
					onClick={() => props.dispatch("db.export-selection")}
					title="Export selection"
					aria-label="Export selection"
				>
					<DatabaseExportIcon size={toolbarIconSize(20)} />
				</IconButton>
				<Show when={props.showDelete !== false}>
					<IconButton
						variant={props.restoreMode ? "success" : "danger"}
						disabled={props.selectionCount === 0 || props.deleting}
						onClick={() => props.dispatch("db.delete-games")}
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
				<IconButton
					onClick={() => props.dispatch("db.open-properties")}
					title="Database properties"
					aria-label="Database properties"
				>
					<InfoIcon size={toolbarIconSize(20)} />
				</IconButton>
			</div>
		</Toolbar>
	);
}
