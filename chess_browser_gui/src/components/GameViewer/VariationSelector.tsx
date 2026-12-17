import { createSignal, For, onMount, Show } from "solid-js";
import {
	useAction,
	useDispatch,
	type VariationSelectionContext,
} from "../../actions";
import type { GameTreeNode } from "../../commands";
import {
	nagQuality,
	nagSymbolStr,
	primaryNagQuality,
} from "../../lib/nagRegistry";
import { fenMoveNumber } from "../../lib/ply";
import { formatSan, sanWithSuffix } from "../../lib/sanFormat";
import { useGameViewerConfig } from "../../stores/gameViewerConfigStore";
import { Modal } from "../ui/Modal";
import "./VariationSelector.css";

interface VariationSelectorProps {
	parent: GameTreeNode;
	children: GameTreeNode[];
	onSelect: (childIndex: number) => void;
	onCancel: () => void;
}

function moveNumberFor(parent: GameTreeNode): number {
	return fenMoveNumber(parent.fen) ?? 1;
}

export function VariationSelector(props: VariationSelectorProps) {
	const [selectedIndex, setSelectedIndex] = createSignal(-1);
	const dispatch = useDispatch();
	const gvConfig = useGameViewerConfig();

	const options = () => props.children;

	function confirm() {
		props.onSelect(selectedIndex());
	}

	useAction({
		id: "variation.select",
		run: (ctx) => setSelectedIndex((ctx as VariationSelectionContext).index),
	});

	useAction({
		id: "variation.previous",
		run: () => setSelectedIndex((prev) => Math.max(0, prev - 1)),
	});
	useAction({
		id: "variation.next",
		run: () =>
			setSelectedIndex((prev) => Math.min(options().length - 1, prev + 1)),
	});
	useAction({ id: "variation.confirm", run: confirm });
	useAction({ id: "variation.cancel", run: props.onCancel });

	onMount(() => {
		setSelectedIndex(0);
	});

	const moveNumber = moveNumberFor(props.parent);
	const movePrefix = `${moveNumber}${props.parent.turn_color === "white" ? "." : "..."}`;

	return (
		<Modal
			size="sm"
			onClose={() => dispatch("variation.cancel")}
			class="variation-selector"
			title="Choose a continuation"
		>
			<div class="variation-selector__list">
				<For each={options()}>
					{(child, i) => {
						const moveQuality =
							child.nags.length > 0
								? (primaryNagQuality(child.nags) ?? "other")
								: undefined;

						return (
							<div
								class="variation-selector__option"
								classList={{
									"variation-selector__option--selected":
										i() === selectedIndex(),
								}}
								onClick={() => {
									dispatch("variation.select", { index: i() });
									dispatch("variation.confirm");
								}}
							>
								<span class="variation-selector__marker">
									{i() === selectedIndex() ? "\u25CF" : "\u25CB"}
								</span>
								<span
									class="variation-selector__move"
									classList={{
										[`variation-selector__move--${moveQuality}`]:
											moveQuality !== undefined,
									}}
								>
									<span class="variation-selector__number">{movePrefix}</span>
									<span class="variation-selector__san">
										{formatSan(
											sanWithSuffix(
												child.san,
												child.is_check,
												child.is_checkmate,
											),
											gvConfig.notationStyle(),
										)}
									</span>
									<Show when={child.nags.length > 0}>
										<span class="variation-selector__nags">
											{child.nags.map((n) => (
												<span
													class={`variation-selector__nag variation-selector__nag--${nagQuality(n)}`}
												>
													{nagSymbolStr(n)}
												</span>
											))}
										</span>
									</Show>
								</span>
								<span class="variation-selector__label">
									{i() === 0 ? "(mainline)" : "(variation)"}
								</span>
								<Show when={child.comment}>
									<span class="variation-selector__comment">
										{child.comment}
									</span>
								</Show>
							</div>
						);
					}}
				</For>
			</div>
		</Modal>
	);
}
