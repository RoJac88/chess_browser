import { Show } from "solid-js";
import type { ActionId } from "../../actions";
import { toolbarIconSize } from "../../uiPreferences";
import {
	AnalyzeIcon,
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
	TrackersIcon,
} from "../icons";
import { IconButton } from "../ui/IconButton";
import { Toolbar, ToolbarSpacer } from "../ui/Toolbar";
import { ToolbarButton } from "../ui/ToolbarButton";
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
	showAnalyze?: boolean;
	analyzeDisabled?: boolean;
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
	showTrackers?: boolean;
	trackerDueCount?: number;
	trackersBusy?: boolean;
	onOpenTrackers?: () => void;
}

export function GamesToolbar(props: GamesToolbarProps) {
	return (
		<Toolbar class="games-toolbar">
			<div class="games-toolbar__actions">
				<div class="games-toolbar__group">
					<Show when={props.showCreateGame !== false}>
						<ToolbarButton
							dispatch={props.dispatch}
							action="game.new-game"
							icon={NewGameIcon}
							title="New game"
						/>
					</Show>
					<ToolbarButton
						dispatch={props.dispatch}
						action="table.activate"
						icon={OpenGameIcon}
						title="Open selected game"
						disabled={props.selectionCount === 0}
					/>
				</div>
				<div class="games-toolbar__group">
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
				</div>
				<div class="games-toolbar__group">
					<Show when={props.showCopy !== false}>
						<ToolbarButton
							dispatch={props.dispatch}
							action="table.copy"
							icon={CopyIcon}
							title="Copy selected games"
							disabled={props.selectionCount === 0}
						/>
					</Show>
					<Show when={props.showAppend !== false}>
						<ToolbarButton
							dispatch={props.dispatch}
							action="db.append-to-app-clipboard"
							icon={ClipboardPlusIcon}
							title="Append selected games to app clipboard"
							disabled={props.selectionCount === 0}
						/>
					</Show>
					<Show when={props.showPaste !== false}>
						<ToolbarButton
							dispatch={props.dispatch}
							action="table.paste"
							icon={PasteIcon}
							title="Paste games from clipboard"
						/>
					</Show>
					<Show when={props.showMoveToSystem}>
						<ToolbarButton
							dispatch={props.dispatch}
							action="clipboard.move-games"
							icon={MoveIcon}
							title="Move selected games to system clipboard"
							disabled={props.selectionCount === 0 || !!props.moving}
						/>
					</Show>
				</div>
				<div class="games-toolbar__group">
					<Show when={props.showImport !== false}>
						<ToolbarButton
							dispatch={props.dispatch}
							action="db.import"
							icon={DatabaseImportIcon}
							title="Import databases"
						/>
					</Show>
					<Show when={props.showExport !== false}>
						<ToolbarButton
							dispatch={props.dispatch}
							action="db.export-selection"
							icon={DatabaseExportIcon}
							title="Export selection"
							disabled={props.selectionCount === 0}
						/>
					</Show>
				</div>
				<div class="games-toolbar__group">
					<Show when={props.showClearAppClipboard}>
						<ToolbarButton
							dispatch={props.dispatch}
							action="clipboard.clear-app-clipboard"
							icon={EraserIcon}
							title="Clear app clipboard"
							disabled={(props.totalCount ?? 0) === 0 || !!props.clearing}
						/>
					</Show>
					<Show when={props.showAnalyze}>
						<ToolbarButton
							dispatch={props.dispatch}
							action="db.analyze-games"
							icon={AnalyzeIcon}
							title="Analyze selected games with engine"
							disabled={!!props.analyzeDisabled}
						/>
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
										? "Deleting…"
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
			</div>
			<Show when={props.showInfo !== false || props.showTrackers}>
				<ToolbarSpacer />
				<div class="games-toolbar__info">
					<Show when={props.showTrackers}>
						<IconButton
							onClick={() => props.onOpenTrackers?.()}
							title={
								props.trackersBusy
									? "Trackers are running"
									: "Trackers for this database"
							}
							aria-label="Trackers for this database"
						>
							<Show
								when={props.trackersBusy}
								fallback={<TrackersIcon size={toolbarIconSize(20)} />}
							>
								<span class="spinner spinner--mini" />
							</Show>
							<Show when={(props.trackerDueCount ?? 0) > 0}>
								<span class="games-toolbar__badge">
									{props.trackerDueCount}
								</span>
							</Show>
						</IconButton>
					</Show>
					<Show when={props.showInfo !== false}>
						<ToolbarButton
							dispatch={props.dispatch}
							action="db.open-properties"
							icon={InfoIcon}
							title="Database properties"
							disabled={!!props.infoDisabled}
						/>
					</Show>
				</div>
			</Show>
		</Toolbar>
	);
}
