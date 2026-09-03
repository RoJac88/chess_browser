import { createMemo, createSignal, For, Show } from "solid-js";
import type { EngineConfig } from "../../types";
import { WRITE_EVAL_POLICIES } from "../../types";
import { EngineIcon, NewGameIcon, StarIcon } from "../icons";
import { Button } from "../ui/Button";
import { CheckboxRow } from "../ui/CheckboxRow";
import { ConfirmDialog } from "../ui/ConfirmDialog";
import { EmptyState } from "../ui/EmptyState";
import { Field } from "../ui/Field";
import { NumberInput } from "../ui/NumberInput";
import { Section } from "../ui/Section";
import { SelectField } from "../ui/SelectField";
import { EngineDialog } from "./EngineDialog";
import type { Engine } from "./types";
import "./EnginesSection.css";

interface DialogState {
	mode: "add" | "edit";
	engine?: Engine;
}

interface EnginesSectionProps {
	engines: EngineConfig[];
	onEnginesChange: (engines: EngineConfig[]) => void;
	maxDepth: number | null;
	writeEvalPolicy: string | null;
	onMaxDepthChange: (depth: number | null) => void;
	onWriteEvalPolicyChange: (policy: string | null) => void;
	disableStockfishAutodetect: boolean | null;
	onDisableStockfishAutodetectChange: (value: boolean) => void;
}

export function EnginesSection(props: EnginesSectionProps) {
	const uiEngines = createMemo<Engine[]>(() =>
		props.engines.map((engine, index) => ({ ...engine, id: index })),
	);
	const [selectedId, setSelectedId] = createSignal<number | null>(null);
	const [dialog, setDialog] = createSignal<DialogState | null>(null);
	const [deleteTarget, setDeleteTarget] = createSignal<Engine | null>(null);
	const [maxDepthPreview, setMaxDepthPreview] = createSignal<string | null>(
		null,
	);
	const [draggingId, setDraggingId] = createSignal<number | null>(null);
	const [dragOverId, setDragOverId] = createSignal<number | null>(null);

	const selectedEngine = createMemo(
		() => uiEngines().find((engine) => engine.id === selectedId()) ?? null,
	);

	const persist = (engines: Engine[]) => {
		props.onEnginesChange(engines.map(({ id: _id, ...engine }) => engine));
	};

	const openAdd = () => {
		setDialog({ mode: "add" });
	};

	const openConfig = () => {
		const engine = selectedEngine();
		if (engine) setDialog({ mode: "edit", engine });
	};

	const handleSave = (data: Omit<Engine, "id">) => {
		const state = dialog();
		if (!state) return;
		if (state.mode === "edit" && state.engine) {
			const target = state.engine;
			persist(
				uiEngines().map((engine) =>
					engine.id === target.id ? { ...engine, ...data } : engine,
				),
			);
		} else {
			const id =
				uiEngines().reduce((max, engine) => Math.max(max, engine.id), -1) + 1;
			persist([...uiEngines(), { id, ...data }]);
			setSelectedId(id);
		}
		setDialog(null);
	};

	const confirmDelete = () => {
		const target = deleteTarget();
		if (!target) return;
		persist(uiEngines().filter((engine) => engine.id !== target.id));
		if (selectedId() === target.id) setSelectedId(null);
		setDeleteTarget(null);
	};

	const handleDragStart = (engine: Engine, e: DragEvent) => {
		e.dataTransfer!.effectAllowed = "move";
		e.dataTransfer!.setData("text/plain", String(engine.id));
		setDraggingId(engine.id);
	};

	const handleDragOver = (engine: Engine, e: DragEvent) => {
		e.preventDefault();
		e.dataTransfer!.dropEffect = "move";
		setDragOverId(engine.id);
	};

	const handleDrop = (engine: Engine, e: DragEvent) => {
		e.preventDefault();
		const sourceId =
			draggingId() ?? Number(e.dataTransfer!.getData("text/plain"));
		const targetId = engine.id;
		setDraggingId(null);
		setDragOverId(null);
		if (sourceId === targetId) return;

		const list = uiEngines();
		const sourceIdx = list.findIndex((item) => item.id === sourceId);
		const targetIdx = list.findIndex((item) => item.id === targetId);
		if (sourceIdx < 0 || targetIdx < 0) return;

		const next = [...list];
		const [moved] = next.splice(sourceIdx, 1);
		next.splice(targetIdx, 0, moved);
		persist(next);
		setSelectedId(targetIdx);
	};

	const handleDragEnd = () => {
		setDraggingId(null);
		setDragOverId(null);
	};

	return (
		<div class="engines-section">
			<div class="engines-section__header">
				<div>
					<h3 class="engines-section__title">Engines</h3>
					<p class="engines-section__description">
						Manage UCI engines used for analysis.
					</p>
				</div>
				<Button
					variant="primary"
					onClick={openAdd}
					title="Add a new UCI engine"
				>
					<NewGameIcon size={14} />
					Add UCI engine
				</Button>
			</div>

			<div class="engines-section__list">
				<Show
					when={uiEngines().length > 0}
					fallback={
						<EmptyState
							variant="padded"
							class="empty-state--muted"
							message="No engines configured yet."
						/>
					}
				>
					<For each={uiEngines()}>
						{(engine) => (
							<button
								type="button"
								class="list-row"
								classList={{
									"list-row--selected": engine.id === selectedId(),
									"list-row--primary": engine.id === 0,
									"list-row--dragging": engine.id === draggingId(),
									"list-row--drag-over":
										engine.id === dragOverId() && engine.id !== draggingId(),
								}}
								onClick={() => setSelectedId(engine.id)}
								draggable={true}
								onDragStart={(e: DragEvent) => handleDragStart(engine, e)}
								onDragOver={(e: DragEvent) => handleDragOver(engine, e)}
								onDragLeave={(e: DragEvent) => {
									const target = e.currentTarget as Element | null;
									if (
										target &&
										(!e.relatedTarget ||
											!target.contains(e.relatedTarget as Node)) &&
										dragOverId() === engine.id
									) {
										setDragOverId(null);
									}
								}}
								onDrop={(e: DragEvent) => handleDrop(engine, e)}
								onDragEnd={handleDragEnd}
							>
								<span class="list-row__icon">
									<EngineIcon size={16} />
								</span>
								<span class="list-row__name">{engine.name}</span>
								<Show when={engine.id === 0}>
									<span class="engines-section__primary" title="Primary engine">
										<StarIcon size={12} />
										Primary
									</span>
								</Show>
							</button>
						)}
					</For>
				</Show>
			</div>

			<div class="engines-section__actions">
				<Button
					onClick={openConfig}
					disabled={!selectedEngine()}
					title="Configure the selected engine"
				>
					Config
				</Button>
				<Button
					variant="danger"
					onClick={() => setDeleteTarget(selectedEngine())}
					disabled={!selectedEngine()}
					title="Remove the selected engine"
				>
					Delete
				</Button>
			</div>

			<Section title="Discovery">
				<CheckboxRow
					checked={!props.disableStockfishAutodetect}
					onChange={(checked) =>
						props.onDisableStockfishAutodetectChange(!checked)
					}
					label="Automatically discover Stockfish on startup"
				/>
				<p class="engines-section__tip">
					When no engines are configured, the app searches default install
					locations and PATH for Stockfish, checks it with a UCI handshake, and
					adds it automatically. Disable to stay empty.
				</p>
			</Section>

			<Section title="Common" description="Settings shared by all engines.">
				<Field label="Max depth">
					<NumberInput
						defaultValue={String(props.maxDepth ?? 0)}
						value={maxDepthPreview() ?? String(props.maxDepth ?? 0)}
						min={1}
						onInput={(value) => {
							setMaxDepthPreview(value);
						}}
						onBlur={(value) => {
							setMaxDepthPreview(null);
							const parsed = Number.parseInt(value, 10);
							props.onMaxDepthChange(
								Number.isNaN(parsed) || parsed < 1 ? 0 : parsed,
							);
						}}
						ariaLabel="Max depth"
					/>
				</Field>

				<Field label="Write eval policy">
					<SelectField
						options={[...WRITE_EVAL_POLICIES]}
						optionValue={(policy) => policy.value}
						optionLabel={(policy) => policy.label}
						value={
							WRITE_EVAL_POLICIES.find(
								(policy) => policy.value === props.writeEvalPolicy,
							) ?? WRITE_EVAL_POLICIES[2]
						}
						onChange={(policy) =>
							props.onWriteEvalPolicyChange(policy?.value ?? null)
						}
						ariaLabel="Write eval policy"
					/>
					<p class="engines-section__tip">
						Controls whether the engine evaluation is written to the move
						comments once the analysis reaches the max depth.
					</p>
				</Field>
			</Section>

			<Show when={dialog()}>
				{(state) => (
					<EngineDialog
						mode={state().mode}
						engine={state().engine}
						onSave={handleSave}
						onClose={() => setDialog(null)}
					/>
				)}
			</Show>

			<Show when={deleteTarget()}>
				{(target) => (
					<ConfirmDialog
						title="Remove engine"
						message={
							<>
								Remove <strong>{target().name}</strong> from the configured
								engines?
							</>
						}
						confirmLabel="Remove"
						danger
						onConfirm={confirmDelete}
						onCancel={() => setDeleteTarget(null)}
					/>
				)}
			</Show>
		</div>
	);
}
