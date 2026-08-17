import { createMemo, createSignal, Show } from "solid-js";
import type { BoardBehaviorConfig, Config, StyleCatalog } from "../types";
import { applyBoardStyles } from "../boardStyles";
import { saveConfig } from "../commands";
import { showError } from "../notify";
import { capitalize } from "../utils";
import { CheckboxRow } from "./ui/CheckboxRow";
import { Field } from "./ui/Field";
import { Section } from "./ui/Section";
import { SelectField } from "./ui/SelectField";
import { SettingsBoardPreview } from "./SettingsBoardPreview";

interface BoardStylesSectionProps {
	config: Config | null;
	catalog: StyleCatalog;
	onConfigChange: (config: Config) => void;
}

export function BoardStylesSection(props: BoardStylesSectionProps) {
	const [busy, setBusy] = createSignal(false);
	const [refreshKey, setRefreshKey] = createSignal(0);
	const [diagnostics, setDiagnostics] = createSignal<string[]>([]);

	const pieceOptions = createMemo(() =>
		unique([
			...props.catalog.pieceSets,
			...Object.keys(props.config?.pieceSets ?? {}),
		]),
	);
	const boardOptions = createMemo(() =>
		unique([
			...props.catalog.boardStyles,
			...Object.keys(props.config?.boards ?? {}),
		]),
	);

	const applyChange = async (patch: Partial<Pick<Config, "pieceSet" | "boardStyle">>) => {
		const previous = props.config;
		if (!previous || busy()) return;

		const next = { ...previous, ...patch };
		setBusy(true);
		setDiagnostics([]);
		try {
			const result = await applyBoardStyles(next);
			if (!result.applied) {
				setDiagnostics(result.diagnostics);
				await applyBoardStyles(previous);
				return;
			}

			try {
				await saveConfig(next);
				props.onConfigChange(next);
				setRefreshKey((value) => value + 1);
			} catch (error) {
				await applyBoardStyles(previous);
				throw error;
			}
		} catch (error) {
			const message = error instanceof Error ? error.message : String(error);
			showError("Failed to save board settings", message);
			setDiagnostics([message]);
		} finally {
			setBusy(false);
		}
	};

	const handleBehaviorChange = async (patch: Partial<BoardBehaviorConfig>) => {
		const previous = props.config;
		if (!previous) return;

		const current: BoardBehaviorConfig = previous.boardBehavior ?? {
			showDests: true,
			draggable: true,
			highlightLastMove: true,
			highlightCheck: true,
			showCoordinates: true,
		};
		const updated = { ...current, ...patch };
		const next = { ...previous, boardBehavior: updated };
		props.onConfigChange(next);

		try {
			await saveConfig(next);
		} catch (err) {
			showError(
				"Failed to save board behavior settings",
				err instanceof Error ? err.message : String(err),
			);
			props.onConfigChange(previous);
		}
	};

	return (
		<div class="board-styles-section">
			<Section
				title="Board & Pieces"
				description="Choose the board and piece set used throughout the application. Changes apply immediately."
			>
				<div class="board-styles-section__layout">
					<div class="board-styles-section__preview-wrap">
						<SettingsBoardPreview refreshKey={refreshKey()} boardBehavior={props.config?.boardBehavior ?? undefined} />
					</div>

					<div class="board-styles-section__controls">
						<Field label="Board Style">
							<SelectField
								options={boardOptions()}
								optionValue={(option) => option}
								optionLabel={(option) => capitalize(option)}
								value={props.config?.boardStyle ?? "brown"}
								onChange={(value) => value && void applyChange({ boardStyle: value })}
								ariaLabel="Board style"
								disabled={busy()}
							/>
						</Field>

						<Field label="Piece Set">
							<SelectField
								options={pieceOptions()}
								optionValue={(option) => option}
								optionLabel={(option) => capitalize(option)}
								value={props.config?.pieceSet ?? "cburnett"}
								onChange={(value) => value && void applyChange({ pieceSet: value })}
								ariaLabel="Piece set"
								disabled={busy()}
							/>
						</Field>

						<Show when={diagnostics().length > 0}>
							<div class="board-styles-section__diagnostic" role="alert">
								{diagnostics().join(" ")}
							</div>
						</Show>
					</div>
				</div>
			</Section>

			<Section
				title="Board Behavior"
				description="Control how the board displays and accepts move input."
			>
				<Field label="Show destinations">
					<CheckboxRow
						checked={props.config?.boardBehavior?.showDests ?? true}
						onChange={(v) => handleBehaviorChange({ showDests: v })}
						label="Show legal move indicators when a piece is selected"
					/>
				</Field>

				<Field label="Draggable pieces">
					<CheckboxRow
						checked={props.config?.boardBehavior?.draggable ?? true}
						onChange={(v) => handleBehaviorChange({ draggable: v })}
						label="Allow drag-and-drop to make moves"
					/>
				</Field>

				<Field label="Highlight last move">
					<CheckboxRow
						checked={props.config?.boardBehavior?.highlightLastMove ?? true}
						onChange={(v) => handleBehaviorChange({ highlightLastMove: v })}
						label="Highlight the origin and destination squares of the last move"
					/>
				</Field>

				<Field label="Highlight check">
					<CheckboxRow
						checked={props.config?.boardBehavior?.highlightCheck ?? true}
						onChange={(v) => handleBehaviorChange({ highlightCheck: v })}
						label="Highlight the king square when in check"
					/>
				</Field>

				<Field label="Show coordinates">
					<CheckboxRow
						checked={props.config?.boardBehavior?.showCoordinates ?? true}
						onChange={(v) => handleBehaviorChange({ showCoordinates: v })}
						label="Display file and rank labels on the board"
					/>
				</Field>
			</Section>
		</div>
	);
}

function unique(values: string[]): string[] {
	return [...new Set(values)];
}
