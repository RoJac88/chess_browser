import { createSignal, Show } from "solid-js";
import type { EngineConfig } from "../../commands";
import { formatCount } from "../../lib/format";
import { ConfirmDialog } from "../ui/ConfirmDialog";
import { FormField } from "../ui/FormField";
import { NumberInput } from "../ui/NumberInput";
import { SelectField } from "../ui/SelectField";

const MAX_DEPTH = 99;

/**
 * Confirms a database-pane engine analysis: which engine, how deep (defaults
 * to the configured auto-pause depth) and how many games it will annotate.
 */
export function AnalyzeGamesDialog(props: {
	engines: EngineConfig[];
	defaultDepth: number;
	gameCount: number;
	busy: boolean;
	error: string | null;
	onConfirm: (engine: EngineConfig, depth: number) => void;
	onCancel: () => void;
}) {
	const [engine, setEngine] = createSignal<EngineConfig | null>(
		props.engines[0] ?? null,
	);
	const [depthText, setDepthText] = createSignal(String(props.defaultDepth));
	const depth = () => {
		const value = Number.parseInt(depthText(), 10);
		return Number.isFinite(value)
			? Math.max(1, Math.min(MAX_DEPTH, value))
			: props.defaultDepth;
	};
	const games = () =>
		props.gameCount === 1
			? "the selected game"
			: `${formatCount(props.gameCount)} games`;

	function confirm() {
		const chosen = engine();
		if (chosen && !props.busy) props.onConfirm(chosen, depth());
	}

	return (
		<ConfirmDialog
			title="Analyze with engine"
			message={
				<>
					Annotate {games()} with evaluations, mistakes, good moves and opening
					notes from the reference database. The annotated games are saved back
					to this database; it runs in the background and can be cancelled from
					the Tasks pane.
				</>
			}
			confirmLabel="Analyze"
			busy={props.busy}
			busyTitle="Queuing analysis…"
			error={props.error}
			onConfirm={confirm}
			onCancel={props.onCancel}
		>
			<Show
				when={props.engines.length > 0}
				fallback={
					<p class="dialog__text">
						No UCI engine is configured. Add one in Settings → Engines.
					</p>
				}
			>
				<FormField label="Engine">
					<SelectField
						options={props.engines}
						optionValue="path"
						optionTextValue="name"
						optionLabel={(e) => e?.name ?? ""}
						value={engine()}
						onChange={(e) => e && setEngine(e)}
						ariaLabel="Engine"
					/>
				</FormField>
				<FormField label="Depth per move">
					<NumberInput
						defaultValue={depthText()}
						value={depthText()}
						min={1}
						max={MAX_DEPTH}
						size="numeric"
						ariaLabel="Search depth per move"
						onInput={setDepthText}
					/>
				</FormField>
			</Show>
		</ConfirmDialog>
	);
}
