import { createSignal, For, onMount, Show } from "solid-js";
import {
	useAction,
	useDispatch,
	type VariationSelectionContext,
} from "../../actions";
import type { GameTreeNode } from "../../types";
import { Modal } from "../ui/Modal";
import "./VariationSelector.css";

interface VariationSelectorProps {
	children: GameTreeNode[];
	onSelect: (childIndex: number) => void;
	onCancel: () => void;
}

export function VariationSelector(props: VariationSelectorProps) {
	const [selectedIndex, setSelectedIndex] = createSignal(-1);
	const dispatch = useDispatch();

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

	return (
		<Modal
			onClose={() => dispatch("variation.cancel")}
			class="variation-selector"
			ariaLabel="Select continuation"
		>
			<div class="variation-selector__title">Select continuation</div>
			<For each={options()}>
				{(child, i) => (
					<div
						class="variation-selector__option"
						classList={{
							"variation-selector__option--selected": i() === selectedIndex(),
						}}
						onClick={() => {
							dispatch("variation.select", { index: i() });
							dispatch("variation.confirm");
						}}
					>
						<span class="variation-selector__marker">
							{i() === selectedIndex() ? "\u25CF" : "\u25CB"}
						</span>
						<span class="variation-selector__san">{child.san}</span>
						<span class="variation-selector__label">
							{i() === 0 ? "(mainline)" : "(variation)"}
						</span>
						<Show when={child.comment}>
							<span class="variation-selector__comment">{child.comment}</span>
						</Show>
					</div>
				)}
			</For>
		</Modal>
	);
}
