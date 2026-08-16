import { createMemo, createSignal, Show } from "solid-js";
import type { Config, StyleCatalog } from "../types";
import { applyBoardStyles } from "../boardStyles";
import { saveConfig } from "../commands";
import { showError } from "../notify";
import { capitalize } from "../utils";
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

	return (
		<div class="board-styles-section">
			<Section
				title="Board & Pieces"
				description="Choose the board and piece set used throughout the application. Changes apply immediately."
			>
				<div class="board-styles-section__layout">
					<div class="board-styles-section__preview-wrap">
						<SettingsBoardPreview refreshKey={refreshKey()} />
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
				description="Additional board settings will be added here in the future."
			>
				<div class="settings-modal__placeholder">
					<p>More board settings coming soon.</p>
				</div>
			</Section>
		</div>
	);
}

function unique(values: string[]): string[] {
	return [...new Set(values)];
}
