import { Switch } from "@kobalte/core/switch";
import { createMemo, createSignal, Show } from "solid-js";
import type { GameTreeNode } from "../../types";
import { GearIcon } from "../icons";
import "./EvalPane.css";

interface EvalPaneProps {
	tree: GameTreeNode;
	currentPath: number[];
	enabled: boolean;
	onToggleEnabled: (next: boolean) => void;
	onOpenSettings: () => void;
}

function nodeAtPath(tree: GameTreeNode, path: number[]): GameTreeNode | null {
	let node = tree;
	for (const i of path) {
		const child = node.children[i];
		if (!child) return null;
		node = child;
	}
	return node;
}

function evalAtPath(tree: GameTreeNode, path: number[]): string | null {
	const node = nodeAtPath(tree, path);
	if (!node) return null;
	return node.tags.find((t) => t.key === "%eval")?.value ?? null;
}

export function EvalPane(props: EvalPaneProps) {
	const [enabled, setEnabled] = createSignal(props.enabled);
	const evalValue = createMemo(() => evalAtPath(props.tree, props.currentPath));

	return (
		<div class="eval-pane" aria-label="Engine evaluation">
			<div class="eval-pane__controls">
				<div class="eval-pane__left">
					<Switch
						class="eval-pane__switch"
						checked={enabled()}
						onChange={(next) => {
							setEnabled(next);
							props.onToggleEnabled(next);
						}}
					>
						<Switch.Input class="eval-pane__switch-input" />
						<Switch.Control class="eval-pane__switch-control">
							<Switch.Thumb class="eval-pane__switch-thumb" />
						</Switch.Control>
					</Switch>

					<span
						class="eval-pane__eval"
						classList={{ "eval-pane__eval--empty": !evalValue() }}
					>
						{evalValue() ?? ""}
					</span>
				</div>
				<div class="eval-pane__info">
					<span class="eval-pane__info-name">No engine configured</span>
					<span class="eval-pane__info-detail">
						<span>depth — · — Mn/s</span>
					</span>
				</div>

				<button
					type="button"
					class="eval-pane__gear"
					title="Engine settings"
					aria-label="Engine settings"
					onClick={props.onOpenSettings}
				>
					<GearIcon size={14} />
				</button>
			</div>

			<Show when={enabled()}>
				<div class="eval-pane__lines" aria-label="Engine analysis lines">
					<div class="eval-pane__line-move">1. e4 c5</div>
					<div class="eval-pane__line-eval">+0.32 / -0.28</div>
					<div class="eval-pane__line-move">2. Nf3 d6</div>
					<div class="eval-pane__line-eval">+0.35 / -0.25</div>
				</div>
			</Show>
		</div>
	);
}
