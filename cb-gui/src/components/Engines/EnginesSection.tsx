import { createMemo, createSignal, For, Show } from "solid-js";
import { EngineIcon, NewGameIcon } from "../icons";
import { Button } from "../ui/Button";
import { ConfirmDialog } from "../ui/ConfirmDialog";
import { EngineDialog } from "./EngineDialog";
import type { Engine } from "./types";
import "./EnginesSection.css";

const MOCK_ENGINES: Engine[] = [
	{
		id: 1,
		name: "Stockfish 17 x64",
		path: "/usr/bin/stockfish",
		settings: {
			threads: "4",
			hash: "128",
			multiPv: "1",
			moveOverhead: "10",
			ponder: false,
			ownBook: true,
			limitStrength: false,
		},
	},
	{
		id: 2,
		name: "Lc0 v0.31.2",
		path: "/usr/bin/lc0",
		settings: {
			threads: "2",
			hash: "256",
			multiPv: "1",
			moveOverhead: "10",
			ponder: false,
			ownBook: true,
			limitStrength: false,
		},
	},
];

interface DialogState {
	mode: "add" | "edit";
	engine?: Engine;
}

export function EnginesSection() {
	const [engines, setEngines] = createSignal<Engine[]>(MOCK_ENGINES);
	const [selectedId, setSelectedId] = createSignal<number | null>(null);
	const [dialog, setDialog] = createSignal<DialogState | null>(null);
	const [deleteTarget, setDeleteTarget] = createSignal<Engine | null>(null);

	const selectedEngine = createMemo(
		() => engines().find((engine) => engine.id === selectedId()) ?? null,
	);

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
			setEngines((prev) =>
				prev.map((engine) =>
					engine.id === target.id ? { ...engine, ...data } : engine,
				),
			);
		} else {
			const id =
				engines().reduce((max, engine) => Math.max(max, engine.id), 0) + 1;
			setEngines((prev) => [...prev, { id, ...data }]);
			setSelectedId(id);
		}
		setDialog(null);
	};

	const confirmDelete = () => {
		const target = deleteTarget();
		if (!target) return;
		setEngines((prev) => prev.filter((engine) => engine.id !== target.id));
		if (selectedId() === target.id) setSelectedId(null);
		setDeleteTarget(null);
	};

	return (
		<div class="engines-section">
			<div class="engines-section__header">
				<div>
					<h3 class="engines-section__title">Engines</h3>
					<p class="engines-section__description">
						Manage UCI engines used for analysis and play. Select an engine to
						configure or remove it.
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
					when={engines().length > 0}
					fallback={
						<div class="engines-section__empty">No engines configured yet.</div>
					}
				>
					<For each={engines()}>
						{(engine) => (
							<button
								type="button"
								class="list-row"
								classList={{
									"list-row--selected": engine.id === selectedId(),
								}}
								onClick={() => setSelectedId(engine.id)}
							>
								<span class="list-row__icon">
									<EngineIcon size={16} />
								</span>
								<span class="list-row__name">{engine.name}</span>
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
						onClose={() => setDeleteTarget(null)}
					/>
				)}
			</Show>
		</div>
	);
}
