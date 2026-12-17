import {
	createEffect,
	createMemo,
	For,
	onCleanup,
	Show,
	untrack,
} from "solid-js";
import { type ActionId, useAction } from "../../actions";
import type {
	CommentTag,
	EngineInfo,
	EngineLine,
	GameTreeNode,
	NotationStyle,
} from "../../commands";
import { useEngineAnalysis } from "../../lib/engine";
import { parseEvalTag } from "../../lib/evaluation";
import { formatSan } from "../../lib/sanFormat";
import { useGameStore } from "../../stores/gameStore";
import { useGameViewerConfig } from "../../stores/gameViewerConfigStore";
import { GearIcon, PauseIcon, PlayIcon } from "../icons";
import { Button } from "../ui/Button";
import { IconButton } from "../ui/IconButton";
import { UiSwitch } from "../ui/Switch";
import "./EvalPane.css";

interface EvalPaneProps {
	dispatch: (id: ActionId, context?: unknown) => void;
	windowLabel: string | null;
	onInfo: (info: EngineInfo | null) => void;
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

function evalAtPath(
	tree: GameTreeNode,
	path: number[],
	initialTags: CommentTag[],
): string | null {
	const node = nodeAtPath(tree, path);
	if (!node) return null;
	const tags = path.length === 0 ? initialTags : node.tags;
	const value = tags.find((t) => t.key === "%eval")?.value;
	return value == null ? null : parseEvalTag(value).score;
}

function formatScore(line: EngineLine | undefined): string | null {
	if (!line) return null;
	if (line.scoreMate != null) {
		return line.scoreMate > 0 ? `#+${line.scoreMate}` : `#${line.scoreMate}`;
	}
	if (line.scoreCp == null) return null;
	const pawns = line.scoreCp / 100;
	return pawns >= 0 ? `+${pawns.toFixed(2)}` : pawns.toFixed(2);
}

function formatSymbol(line: EngineLine | undefined): string {
	if (!line) return "=";
	if (line.scoreMate != null) {
		return line.scoreMate > 0 ? "+-" : "-+";
	}
	if (line.scoreCp == null) return "=";
	const cp = line.scoreCp;
	if (cp >= 150) return "+-";
	if (cp >= 50) return "±";
	if (cp >= 15) return "+=";
	if (cp > -15) return "=";
	if (cp > -50) return "=+";
	if (cp > -150) return "∓";
	return "-+";
}

function formatPv(
	pv: string[],
	fen: string,
	notationStyle: NotationStyle,
): string {
	const fields = fen.split(" ");
	let start = 0;
	if (fields.length >= 6) {
		const fullmove = Number.parseInt(fields[5], 10) || 1;
		const ply = (fullmove - 1) * 2 + (fields[1] === "w" ? 0 : 1);
		start = Math.floor(ply / 2);
	}
	const out: string[] = [];
	let ply = start;
	for (const san of pv) {
		const rendered = formatSan(san, notationStyle);
		if (ply % 2 === 0) {
			out.push(`${ply / 2 + 1}.${rendered}`);
		} else {
			out.push(rendered);
		}
		ply += 1;
	}
	return out.join(" ");
}

export function EvalPane(props: EvalPaneProps) {
	const gameStore = useGameStore();
	const configStore = useGameViewerConfig();

	const engine = useEngineAnalysis({
		label: () => props.windowLabel,
		fen: () => gameStore.currentFen(),
		engine: () => configStore.selectedEngine(),
		maxDepth: () => configStore.maxDepth(),
		stopAtMaxDepth: () => configStore.stopAtMaxDepth(),
		lines: () => configStore.lines(),
		onInfo: props.onInfo,
	});

	createEffect(() => {
		const requested = configStore.engineRequestedEnabled();
		const enabled = untrack(() => engine.enabled());
		if (requested) {
			if (!configStore.selectedEngine() || enabled) return;
			props.onInfo(null);
			engine.toggleEnabled(true);
		} else if (enabled) {
			props.onInfo(null);
			engine.toggleEnabled(false);
		}
	});
	onCleanup(() => configStore.setEngineRequestedEnabled(false));

	const pctEval = createMemo(() =>
		evalAtPath(
			gameStore.gameData()!.tree,
			gameStore.currentPath(),
			gameStore.gameData()!.initial_tags,
		),
	);
	const info = createMemo(() => engine.info() as EngineInfo | null);

	const active = createMemo(
		() => engine.enabled() && (info()?.status ?? null) !== "stopped",
	);

	const evalText = createMemo(() => {
		if (active()) {
			const first = info()?.lines[0];
			if (first) return formatScore(first);
		}
		return pctEval();
	});

	const depthText = createMemo(() => {
		if (!engine.enabled()) return "Off";
		const current = info();
		if (!current) return "Starting…";
		const mnps = (current.nps / 1_000_000).toFixed(1);
		return `depth ${current.depth} · ${mnps} Mn/s`;
	});

	const stopped = createMemo(() => info()?.status === "stopped");
	const paused = createMemo(() => info()?.status === "paused");
	const togglePaused = () => {
		if (paused()) engine.continueAnalysis();
		else engine.pauseAnalysis();
	};
	useAction({ id: "engine.toggle-pause", run: togglePaused });

	return (
		<div class="eval-pane">
			<div class="eval-pane__controls">
				<div class="eval-pane__left">
					<Show when={configStore.selectedEngine()}>
						<UiSwitch
							checked={engine.enabled()}
							disabled={stopped()}
							ariaLabel="Toggle engine analysis"
							onChange={(next) =>
								props.dispatch("engine.toggle", { enabled: next })
							}
						/>
					</Show>

					<span
						class="eval-pane__eval"
						classList={{ "eval-pane__eval--empty": !evalText() }}
					>
						{evalText() ?? ""}
					</span>
				</div>
				<div class="eval-pane__info">
					<Show
						when={configStore.selectedEngine()}
						fallback={
							<>
								<span class="eval-pane__info-name eval-pane__info-name--empty">
									No engine
								</span>
								<Button
									variant="ghost"
									size="sm"
									class="eval-pane__add"
									onClick={() => props.dispatch("engine.open-settings")}
								>
									Add engine…
								</Button>
							</>
						}
					>
						{(selected) => (
							<>
								<span class="eval-pane__info-name">{selected().name}</span>
								<span class="eval-pane__info-detail">
									<span>{stopped() ? "Engine stopped" : depthText()}</span>
								</span>
							</>
						)}
					</Show>
				</div>

				<div class="eval-pane__right">
					<Show when={engine.enabled() && !stopped()}>
						<IconButton
							title={paused() ? "Resume analysis" : "Pause analysis"}
							aria-label={paused() ? "Resume analysis" : "Pause analysis"}
							onClick={() => props.dispatch("engine.toggle-pause")}
						>
							<Show when={paused()} fallback={<PauseIcon size={14} />}>
								<PlayIcon size={14} />
							</Show>
						</IconButton>
					</Show>
					<IconButton
						title="Engine settings"
						aria-label="Engine settings"
						onClick={() => props.dispatch("engine.open-settings")}
					>
						<GearIcon size={14} />
					</IconButton>
				</div>
			</div>

			<Show when={engine.enabled()}>
				<ol class="eval-pane__lines">
					<For each={info()?.lines ?? []}>
						{(line) => (
							<li class="eval-pane__line">
								<span class="eval-pane__line-symbol">{formatSymbol(line)}</span>
								<span class="eval-pane__line-eval">
									({formatScore(line) ?? ""})
								</span>
								<span class="eval-pane__line-moves">
									{formatPv(
										line.pv,
										gameStore.currentFen(),
										configStore.notationStyle(),
									)}
								</span>
							</li>
						)}
					</For>
				</ol>
			</Show>
		</div>
	);
}
