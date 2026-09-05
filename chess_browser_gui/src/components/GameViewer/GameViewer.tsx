import {
	createEffect,
	createMemo,
	createSignal,
	onCleanup,
	onMount,
	Show,
} from "solid-js";
import {
	type DrawingChangeContext,
	useAction,
	useDispatch,
} from "../../actions";
import {
	cbhLoadGame,
	clipboardCopyGame,
	clipboardLoadGame,
	copyGamePgn,
	extractError,
	loadGame,
	newGameView,
	pgnLoadGame,
	treeToAnnotations,
	writeClipboardText,
} from "../../commands";
import type { ClipboardPaneKind, DbKind } from "../../dto";
import {
	bookHoverArrowShape,
	composeOverlayShapes,
} from "../../lib/boardOverlays";
import { nagBadgeShapes } from "../../lib/nagBadges";
import { createPaneResize } from "../../lib/usePaneResize";
import { showError, showSuccess } from "../../notify";
import { useConfig } from "../../stores/configStore";
import { createGameStore, GameStoreProvider } from "../../stores/gameStore";
import {
	createGameViewerConfigStore,
	GameViewerConfigProvider,
} from "../../stores/gameViewerConfigStore";
import { loadMovesWidth } from "../../utils";
import { openNewGameWindow, setCurrentWindowTitle } from "../../webview";
import { ConfirmDialog } from "../ui/ConfirmDialog";
import { LoadingState } from "../ui/LoadingState";
import { StatusMessage } from "../ui/StatusMessage";
import { BoardSettingsModal } from "./BoardSettingsModal";
import { BoardViewToolbar } from "./BoardViewToolbar";
import { BookTab } from "./BookTab";
import { Chessboard } from "./Chessboard";
import { ClearAnnotationsDialog } from "./ClearAnnotationsDialog";
import { ClockContextMenu } from "./ClockContextMenu";
import { Clocks } from "./Clocks";
import { EditInitialCommentDialog } from "./EditInitialCommentDialog";
import { EditMoveDialog } from "./EditMoveDialog";
import { EngineSettingsModal } from "./EngineSettingsModal";
import { EvalPane } from "./EvalPane";
import { GameToolbar } from "./GameToolbar";
import { useEvalWriter } from "./hooks/useEvalWriter";
import { useGameNavigation } from "./hooks/useGameNavigation";
import { useGamePersistence } from "./hooks/useGamePersistence";
import { useMoveEditor } from "./hooks/useMoveEditor";
import { useMoveInsertion } from "./hooks/useMoveInsertion";
import { usePasteHandling } from "./hooks/usePasteHandling";
import { usePositionSetup } from "./hooks/usePositionSetup";
import {
	useDisplayActions,
	useEnginePaneActions,
} from "./hooks/useViewerActions";
import { useViewerMenus } from "./hooks/useViewerMenus";
import { useWindowLifecycle } from "./hooks/useWindowLifecycle";
import { buildGameWindowTitle } from "./hooks/windowTitle";
import { InitialCommentContextMenu } from "./InitialCommentContextMenu";
import { InsertMoveDialog } from "./InsertMoveDialog";
import { MoveContextMenu } from "./MoveContextMenu";
import { MoveList } from "./MoveList";
import { MoveNavigator } from "./MoveNavigator";
import { PasteConflictDialog } from "./PasteConflictDialog";
import { PromotionDialog } from "./PromotionDialog";
import { SaveGameDialog } from "./SaveGameDialog";
import { SetPositionDialog } from "./SetPositionDialog";
import { TrainingTab } from "./TrainingTab";
import { UnsavedChangesDialog } from "./UnsavedChangesDialog";
import { VariationSelector } from "./VariationSelector";
import { createViewerSideTab, ViewerSideTabs } from "./ViewerSideTabs";
import "./GameViewer.css";

interface GameViewerProps {
	dbPath: string;
	gameId?: number;
	format?: DbKind | "clipboard";
	pane?: ClipboardPaneKind;
	mode?: "view" | "new";
}

export function GameViewer(props: GameViewerProps) {
	const globalConfig = useConfig();
	const gameStore = createGameStore();
	const configStore = createGameViewerConfigStore();
	const sideTab = createViewerSideTab();

	// maxHistory is not user-editable in the UI; follow config (and any
	// future patch of it) reactively.
	createEffect(() => {
		const maxHistory = globalConfig.config()?.maxHistory;
		if (maxHistory != null && maxHistory > 0) {
			gameStore.setMaxHistory(maxHistory);
		}
	});

	// Host-owned board overlays: previous-move arrow (arrow highlight mode),
	// dashed engine suggestion arrows, and NAG badges annotating the current
	// move. Independent of the drawings toggle; never persisted as PGN
	// drawing tags.
	const [hoveredBookMove, setHoveredBookMove] = createSignal<string | null>(
		null,
	);
	const overlayShapes = () => {
		const shapes = [
			...composeOverlayShapes({
				lastMove: gameStore.currentLastMove(),
				lastMoveHighlight: configStore.lastMoveHighlight(),
				engineInfo: configStore.latestEngineInfo(),
				currentFen: gameStore.currentFen(),
				showEngineArrows: configStore.showEngineArrows(),
			}),
			...(configStore.showMoveAnnotations()
				? nagBadgeShapes(gameStore.currentNode())
				: []),
		];
		// The Book tab previews its hovered row as a heavily faded arrow; the
		// signal can outlive the row (tab switch), so it only applies while
		// the Book tab is the active pane.
		if (sideTab.tab() === "book") {
			const hover = bookHoverArrowShape(hoveredBookMove());
			if (hover) shapes.push(hover);
		}
		return shapes;
	};

	const [boardResetKey, setBoardResetKey] = createSignal(0);
	const bumpBoardReset = () => setBoardResetKey((key) => key + 1);
	const [localShowNavButtons, setLocalShowNavButtons] = createSignal<
		boolean | null
	>(null);
	const showNavButtons = () =>
		localShowNavButtons() ?? configStore.showNavButtons();
	const [showBoardSettings, setShowBoardSettings] = createSignal(false);
	const [showEngineSettings, setShowEngineSettings] = createSignal(false);

	/**
	 * True while no modal owns the keyboard. Assigned once after all hooks
	 * have created their dialog signals; hooks receive the stable wrapper
	 * so their `when` guards read the final implementation.
	 */
	const shortcutsAllowedRef: { current: () => boolean } = {
		current: () => true,
	};
	const shortcutsAllowed = () => shortcutsAllowedRef.current();

	const menus = useViewerMenus();
	const evalWriter = useEvalWriter(gameStore, configStore);
	const navigation = useGameNavigation(gameStore, configStore, {
		shortcutsAllowed,
	});
	const insertion = useMoveInsertion(gameStore, configStore, {
		stopPlay: navigation.stopPlay,
		shortcutsAllowed,
		bumpBoardReset,
	});
	const persistence = useGamePersistence(props, gameStore, evalWriter, {
		shortcutsAllowed,
	});
	const positionSetup = usePositionSetup(gameStore, {
		shortcutsAllowed,
		bumpBoardReset,
	});
	const paste = usePasteHandling({ gameId: props.gameId }, gameStore, {
		shortcutsAllowed,
		applyInitialPosition: positionSetup.applyInitialPosition,
	});
	const lifecycle = useWindowLifecycle(gameStore);
	const editor = useMoveEditor(gameStore, configStore, menus);
	useEnginePaneActions(configStore);
	useDisplayActions(configStore, {
		toggleNavButtons: () =>
			setLocalShowNavButtons((v) => !(v ?? configStore.showNavButtons())),
	});

	shortcutsAllowedRef.current = () =>
		!(
			navigation.showVariationSelector() ||
			insertion.showInsertDialog() ||
			persistence.showSaveDialog() ||
			editor.editTarget() ||
			paste.pendingPaste() ||
			paste.pendingPastePosition() ||
			editor.showClearDialog() ||
			showEngineSettings() ||
			showBoardSettings() ||
			lifecycle.showUnsavedDialog() ||
			positionSetup.showSetPositionDialog()
		);

	const gameId = () => props.gameId ?? 0;

	const dispatch = useDispatch();
	useAction({ id: "game.new-game", run: handleNewGame });
	function handleNewGame() {
		if (props.format === "clipboard") {
			openNewGameWindow({ kind: "clipboard", pane: props.pane ?? "system" });
			return;
		}
		if (props.format === "chessbase") {
			showError(
				"Read-only database",
				"ChessBase databases are read-only — new games cannot be created here. Use New game in the clipboard or a writable database.",
			);
			return;
		}
		openNewGameWindow({
			kind: "database",
			path: props.dbPath,
			format: props.format === "pgn" ? "pgn" : "chess_browser",
		});
	}

	let contentElement: HTMLDivElement | undefined;
	const movesPane = createPaneResize({
		storageKey: "chessBrowser.movesWidthPercent",
		min: 20,
		max: 75,
		defaultPercent: 33,
		anchor: "right",
		legacyLoadPx: loadMovesWidth,
	});
	const movesWidth = movesPane.percent;
	const isResizing = movesPane.resizing;

	const showClocks = createMemo(() => {
		switch (configStore.clockPaneMode()) {
			case "never":
				return false;
			case "always":
				return true;
			case "when_available":
				return gameStore.hasClocks();
		}
	});

	onMount(async () => {
		try {
			const isPgn = props.format === "pgn";
			const isChessbase = props.format === "chessbase";
			const isClipboard = props.format === "clipboard";
			let data: Awaited<ReturnType<typeof loadGame>>;
			if (props.mode === "new") {
				data = await newGameView();
				await setCurrentWindowTitle("New game");
			} else {
				data = isClipboard
					? await clipboardLoadGame(props.pane ?? "system", gameId())
					: isPgn
						? await pgnLoadGame(props.dbPath, gameId())
						: isChessbase
							? await cbhLoadGame(props.dbPath, gameId())
							: await loadGame(props.dbPath, gameId());
				await setCurrentWindowTitle(buildGameWindowTitle(data.tags, gameId()));
			}
			gameStore.setGameData(data);
			gameStore.setSavedSnapshot(gameStore.editableGameSnapshot(data));
		} catch (e) {
			gameStore.setError(extractError(e).message);
		} finally {
			gameStore.setLoading(false);
		}
	});

	createEffect(() => {
		configStore.setGameHasEvalTags(
			gameStore.gameData()?.has_eval_tags ?? false,
		);
	});

	async function handleCopyGame() {
		const data = gameStore.gameData();
		if (!data) return;
		const annotations = await treeToAnnotations(
			data.initial_comment,
			data.initial_tags,
			data.tree,
		);
		const isPgn = props.format === "pgn";
		const isClipboard = props.format === "clipboard";
		const newGame = props.mode === "new" && gameStore.createdId() === null;
		let pgn: string;
		try {
			pgn = isClipboard
				? await clipboardCopyGame(props.pane ?? "system", gameId(), {
						gameId: gameId(),
						initialFen: data.initial_fen,
						initialComment: data.initial_comment,
						initialTags: data.initial_tags,
						annotations: annotations.moves,
						tags: data.tags,
					})
				: await copyGamePgn(
						props.dbPath,
						isPgn ? "pgn" : "chess_browser",
						newGame,
						{
							gameId: gameId(),
							initialFen: data.initial_fen,
							initialComment: data.initial_comment,
							initialTags: data.initial_tags,
							annotations: annotations.moves,
							tags: data.tags,
						},
					);
		} catch {
			return;
		}
		try {
			await writeClipboardText(pgn);
			showSuccess("Copy game", "Game copied to the clipboard as PGN.");
		} catch {
			showError("Copy game", "Could not write to the clipboard.");
		}
	}

	async function discardAndClose() {
		if (lifecycle.closingWindow()) return;
		lifecycle.setClosingWindow(true);
		await lifecycle.teardownGuardAndClose();
	}

	async function saveAndQuit() {
		if (lifecycle.closingWindow() || persistence.isSaving()) return;
		const data = gameStore.gameData();
		if (!data) return;
		lifecycle.setClosingWindow(true);
		try {
			await persistence.handleSave(data.tags);
		} catch (e) {
			lifecycle.setClosingWindow(false);
			lifecycle.setShowUnsavedDialog(false);
			showError("Save failed", extractError(e).message);
			return;
		}
		persistence.handleSaved(data.tags);
		await lifecycle.teardownGuardAndClose();
	}

	useAction({
		id: "board.change-drawings",
		run: (ctx) => {
			if (!ctx) return;
			const change = ctx as DrawingChangeContext;
			gameStore.handleDrawingChange(
				change.shapes as Parameters<typeof gameStore.handleDrawingChange>[0],
			);
		},
	});
	useAction({
		id: "board.open-settings",
		run: () => setShowBoardSettings(true),
	});
	useAction({
		id: "engine.open-settings",
		run: () => setShowEngineSettings(true),
	});
	useAction({
		id: "game.copy",
		when: shortcutsAllowed,
		run: () => void handleCopyGame(),
	});
	useAction({ id: "game.undo", when: shortcutsAllowed, run: gameStore.undo });
	useAction({ id: "game.redo", when: shortcutsAllowed, run: gameStore.redo });
	useAction({
		id: "game.dismiss-menus",
		when: shortcutsAllowed,
		run: () => {
			menus.closeContextMenu();
			menus.closeClockMenu();
		},
		preventDefault: false,
	});

	function handleWheel(e: WheelEvent) {
		if (!e.shiftKey) {
			const target = e.target as HTMLElement | null;
			const scroller = target?.closest(".move-list");
			if (scroller) {
				const atBottom =
					scroller.scrollTop + scroller.clientHeight >=
					scroller.scrollHeight - 1;
				const atTop = scroller.scrollTop <= 1;
				if ((e.deltaY > 0 && !atBottom) || (e.deltaY < 0 && !atTop)) {
					return;
				}
			}
		}
		e.preventDefault();
		if (e.deltaY > 0) {
			const mode = configStore.mouseWheelMode();
			if (mode === "none") return;
			dispatch(mode === "mainline" ? "move.advance-mainline" : "move.advance");
		} else if (e.deltaY < 0) {
			dispatch("move.back");
		}
	}

	onMount(() => {
		movesPane.installWindowHandlers(() => contentElement);
		onCleanup(() => {
			navigation.stopPlay();
		});
	});

	return (
		<GameStoreProvider store={gameStore}>
			<GameViewerConfigProvider store={configStore}>
				<div
					class="game-viewer"
					classList={{ "game-viewer--resizing": isResizing() }}
				>
					<div class="game-viewer__header">
						<GameToolbar
							dispatch={dispatch}
							isSaving={persistence.isSaving()}
							isReadOnly={props.format === "chessbase"}
						/>
						<Show when={gameStore.gameData() && !gameStore.loading()}>
							<div
								class="game-viewer__header-tabs"
								style={{ width: `${movesWidth()}%` }}
							>
								<ViewerSideTabs
									value={sideTab.tab()}
									onChange={sideTab.setTab}
								/>
							</div>
						</Show>
					</div>
					<Show when={gameStore.loading()}>
						<LoadingState class="loading-state--text" label="Loading game..." />
					</Show>
					<Show when={gameStore.error()}>
						<StatusMessage variant="danger" class="game-viewer__error">
							{gameStore.error()}
						</StatusMessage>
					</Show>
					<Show when={gameStore.gameData() && !gameStore.loading()}>
						<div class="game-viewer__content" ref={contentElement}>
							<div
								class="game-viewer__board-area"
								classList={{
									"game-viewer__board-area--nav-hidden": !showNavButtons(),
								}}
								onWheel={handleWheel}
							>
								<div class="game-viewer__board-wrap">
									<Chessboard
										fen={gameStore.currentFen()}
										orientation={configStore.boardOrientation()}
										turnColor={gameStore.currentTurnColor()}
										isCheck={gameStore.currentIsCheck()}
										lastMove={gameStore.currentLastMove()}
										legalMoves={gameStore.currentLegalMoves()}
										drawingShapes={gameStore.currentDrawingShapes()}
										showDrawingShapes={configStore.showDrawingShapes()}
										overlayShapes={overlayShapes()}
										onUserMove={(from, to) =>
											dispatch("move.user-move", { from, to })
										}
										onDrawingChange={(shapes) =>
											dispatch("board.change-drawings", { shapes })
										}
										boardResetKey={boardResetKey()}
										showDests={configStore.showDests()}
										draggable={configStore.draggable()}
										highlightLastMove={
											configStore.highlightLastMove() &&
											configStore.lastMoveHighlight() === "squares"
										}
										highlightCheck={configStore.highlightCheck()}
										showCoordinates={configStore.showCoordinates()}
										animationDuration={configStore.animationDuration()}
										inputMode={configStore.moveInput()}
										onPromotionNeeded={insertion.openPromotion}
										moveUci={gameStore.currentNode()?.uci ?? ""}
									/>
									<BoardViewToolbar
										dispatch={dispatch}
										showDrawingShapes={configStore.showDrawingShapes()}
										showNavButtons={showNavButtons()}
									/>
								</div>
								<Show when={showNavButtons()}>
									<MoveNavigator
										dispatch={dispatch}
										canGoBack={gameStore.canGoBack()}
										canGoForward={gameStore.canGoForward()}
										isPlaying={configStore.isPlaying()}
									/>
								</Show>
							</div>
							<div
								class="game-viewer__divider"
								onMouseDown={(e) => movesPane.startResize(e, contentElement)}
							/>
							<div
								class="game-viewer__moves-area"
								style={{ width: `${movesWidth()}%` }}
								onWheel={handleWheel}
							>
								<div class="game-viewer__tab-panels">
									<Show when={sideTab.tab() === "notation"}>
										<div class="game-viewer__game-info">
											<div class="game-viewer__game-info-row1">
												<span class="game-viewer__players">
													{gameStore.gameData()!.tags.white}
													<Show
														when={gameStore.gameData()!.tags.white_elo !== null}
													>
														{` (${gameStore.gameData()!.tags.white_elo})`}
													</Show>{" "}
													vs {gameStore.gameData()!.tags.black}
													<Show
														when={gameStore.gameData()!.tags.black_elo !== null}
													>
														{` (${gameStore.gameData()!.tags.black_elo})`}
													</Show>
												</span>
											</div>
											<div class="game-viewer__game-info-row2">
												{gameStore.gameData()!.tags.event}
												{gameStore.gameData()!.tags.event &&
												gameStore.gameData()!.tags.date
													? ", "
													: ""}
												{gameStore.gameData()!.tags.date}
											</div>
										</div>
										<Show when={gameStore.gameData()!.initial_comment}>
											<div
												class="game-viewer__initial-comment"
												onDblClick={() => dispatch("game.edit-initial-comment")}
												onContextMenu={menus.openInitialCommentMenu}
											>
												{gameStore.gameData()!.initial_comment}
											</div>
										</Show>
										<Show when={showClocks()}>
											<Clocks onContextMenu={menus.openClockMenu} />
										</Show>
										<MoveList
											onDoubleClick={(entry) => {
												dispatch("move.jump-to-ply", { path: entry.path });
												dispatch("game.edit-comment", entry);
											}}
											onContextMenu={menus.handleContextMenu}
											onDrawingContextMenu={menus.handleDrawingContextMenu}
										/>
									</Show>
									<Show when={sideTab.tab() === "book"}>
										<BookTab
											onHoverMove={setHoveredBookMove}
											onPlayMove={(uci) => void insertion.playBookMove(uci)}
										/>
									</Show>
									<Show when={sideTab.tab() === "training"}>
										<TrainingTab />
									</Show>
								</div>
								<Show when={configStore.showEnginePane()}>
									<EvalPane
										dispatch={dispatch}
										windowLabel={lifecycle.windowLabel()}
										onInfo={evalWriter.handleEngineInfo}
									/>
								</Show>
							</div>
						</div>
						<Show when={menus.clockMenu()}>
							<ClockContextMenu
								x={menus.clockMenu()!.x}
								y={menus.clockMenu()!.y}
								clocksHidden={configStore.clocksHidden()}
								clocksShowSeconds={configStore.clocksShowSeconds()}
								clocksShowFractional={configStore.clocksShowFractional()}
								onToggleHidden={() => dispatch("game.toggle-clocks-hidden")}
								onToggleSeconds={() => dispatch("game.toggle-clocks-seconds")}
								onToggleFractional={() =>
									dispatch("game.toggle-clocks-fractional")
								}
								onClose={menus.closeClockMenu}
							/>
						</Show>
						<Show when={menus.initialCommentMenu()}>
							<InitialCommentContextMenu
								x={menus.initialCommentMenu()!.x}
								y={menus.initialCommentMenu()!.y}
								onEdit={() => dispatch("game.edit-initial-comment")}
								onClose={menus.closeInitialCommentMenu}
							/>
						</Show>
						<Show
							when={
								navigation.showVariationSelector() && gameStore.currentNode()
							}
						>
							<VariationSelector
								parent={gameStore.currentNode()!}
								children={gameStore.currentNode()!.children}
								onSelect={navigation.selectVariation}
								onCancel={navigation.cancelVariationSelector}
							/>
						</Show>
						<Show
							when={
								insertion.showInsertDialog() && insertion.pendingInsertUci()
							}
						>
							<InsertMoveDialog
								uci={insertion.pendingInsertUci()!}
								canInsertVariation={
									gameStore.currentVariationDepth() <
									insertion.maxVariationDepth
								}
								onInsertAsMainline={() => dispatch("move.insert-mainline")}
								onInsertAsVariation={() => dispatch("move.insert-variation")}
								onCancel={() => dispatch("move.cancel-insert")}
							/>
						</Show>
						<Show when={insertion.showPromotionDialog()}>
							<PromotionDialog
								color={gameStore.currentTurnColor()}
								destSquare={insertion.promotionTo()!}
								onSelect={(role) => dispatch("move.promote-pawn", { role })}
								onCancel={() => dispatch("move.cancel-promotion")}
							/>
						</Show>
						<Show when={paste.pendingPaste()}>
							<PasteConflictDialog
								ply={paste.pendingPaste()!.conflict.ply}
								bufferSan={paste.pendingPaste()!.conflict.buffer_san}
								pastedSan={paste.pendingPaste()!.conflict.pasted_san}
								canInsertVariation={
									paste.pendingPaste()!.conflict.can_insert_variation
								}
								onInsertAsMainline={paste.confirmPasteAsMainline}
								onInsertAsVariation={paste.confirmPasteAsVariation}
								onCancel={paste.cancelPasteDialog}
							/>
						</Show>
						<Show when={paste.pendingPastePosition()}>
							<ConfirmDialog
								title="Set up initial position"
								message="Setting up a different initial position erases all moves and related annotations in this game."
								confirmLabel="Set position"
								danger
								onConfirm={paste.confirmPastePosition}
								onCancel={paste.cancelPastePosition}
							/>
						</Show>
						<Show when={persistence.showSaveDialog()}>
							<SaveGameDialog
								dbPath={persistence.saveDbLabel()}
								gameId={
									props.mode === "new" ? (gameStore.createdId() ?? 0) : gameId()
								}
								tags={gameStore.gameData()!.tags}
								initialFen={gameStore.gameData()!.initial_fen}
								format={props.format ?? "chess_browser"}
								isNew={props.mode === "new" && gameStore.createdId() === null}
								onSave={persistence.handleSave}
								onSaved={persistence.handleSaved}
								onCancel={persistence.closeSaveDialog}
							/>
						</Show>
						<Show when={menus.contextMenu()}>
							<MoveContextMenu
								menu={menus.contextMenu()!}
								dispatch={dispatch}
								initialCommentLabel={
									gameStore.gameData()!.initial_comment
										? "Edit initial comment..."
										: "Add initial comment..."
								}
								isFirstWhiteMove={editor.isFirstWhiteMove}
								onClose={menus.closeContextMenu}
							/>
						</Show>
						<Show when={editor.editTarget()}>
							<EditMoveDialog
								moveLabel={editor.editTarget()!.moveLabel}
								initialComment={editor.editTarget()!.comment}
								tags={editor.editTarget()!.tags}
								clockTag={editor.editTarget()!.clockTag}
								initialNags={editor.editTarget()!.nags}
								activePane={editor.editTarget()!.activePane}
								onSave={editor.saveEdit}
								onCancel={editor.cancelEdit}
							/>
						</Show>
						<Show when={editor.showInitialCommentDialog()}>
							<EditInitialCommentDialog
								initialComment={gameStore.gameData()!.initial_comment ?? ""}
								initialTags={gameStore.gameData()!.initial_tags}
								clockTag={gameStore.gameData()!.clock_tag}
								onSave={editor.saveInitialComment}
								onCancel={editor.cancelInitialCommentEditor}
							/>
						</Show>
						<Show when={editor.showClearDialog()}>
							<ClearAnnotationsDialog
								onConfirm={editor.handleClearAnnotations}
								onCancel={() => editor.setShowClearDialog(false)}
							/>
						</Show>
						<Show
							when={
								positionSetup.showSetPositionDialog() &&
								gameStore.gameData() !== null &&
								!gameStore.loading()
							}
						>
							<SetPositionDialog
								initialFen={gameStore.currentFen()}
								hasMoves={(gameStore.gameData()?.tree.children.length ?? 0) > 0}
								onConfirm={positionSetup.handleSetPosition}
								onCancel={() => positionSetup.setShowSetPositionDialog(false)}
							/>
						</Show>
						<Show when={showEngineSettings()}>
							<EngineSettingsModal
								onSave={(payload) => {
									const restartAnalysis =
										payload.selectedIndex !==
											configStore.selectedEngineIndex() ||
										payload.maxDepth !== configStore.maxDepth() ||
										payload.stopAtMaxDepth !== configStore.stopAtMaxDepth() ||
										payload.lines !== configStore.lines();
									const policyChanged =
										payload.writeEvalPolicy !== configStore.writeEvalPolicy();
									const currentInfo = configStore.latestEngineInfo();
									evalWriter.resetEvalWriteCursor();
									configStore.setSelectedEngineIndex(payload.selectedIndex);
									configStore.setMaxDepth(payload.maxDepth);
									configStore.setStopAtMaxDepth(payload.stopAtMaxDepth);
									configStore.setWriteEvalPolicy(payload.writeEvalPolicy);
									configStore.setLines(payload.lines);
									if (!restartAnalysis && policyChanged && currentInfo) {
										evalWriter.handleEngineInfo(currentInfo);
									}
								}}
								onEngineConfigSaved={(engine, index) => {
									evalWriter.resetEvalWriteCursor();
									configStore.setEnginesList((prev) => {
										const next = [...prev];
										if (index >= 0 && index < next.length) next[index] = engine;
										return next;
									});
								}}
								onClose={() => setShowEngineSettings(false)}
							/>
						</Show>
						<Show when={lifecycle.showUnsavedDialog()}>
							<UnsavedChangesDialog
								busy={lifecycle.closingWindow()}
								saving={persistence.isSaving()}
								onDiscard={discardAndClose}
								onSaveAndQuit={saveAndQuit}
								onCancel={() => lifecycle.setShowUnsavedDialog(false)}
							/>
						</Show>
					</Show>
					<Show when={showBoardSettings()}>
						<BoardSettingsModal onClose={() => setShowBoardSettings(false)} />
					</Show>
				</div>
			</GameViewerConfigProvider>
		</GameStoreProvider>
	);
}
