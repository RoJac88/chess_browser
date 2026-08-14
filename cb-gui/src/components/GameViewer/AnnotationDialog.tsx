import { createSignal, For, onCleanup, onMount } from "solid-js";
import { Button } from "../ui/Button";
import { Modal } from "../ui/Modal";
import { NagToggleGroup } from "./NagToggleGroup";
import {
	categoryMembers,
	NAG_CATEGORIES,
	type NagCategory,
	type NagCategoryId,
	nagCategoryId,
	optionsForCategory,
} from "./nagCategories";
import { hasNagSymbol, nagSymbolStr } from "./nagSymbols";
import "./AnnotationDialog.css";

interface AnnotationDialogProps {
	moveLabel: string;
	initialNags: number[];
	onSave: (nags: number[]) => void;
	onCancel: () => void;
}

function sortedUnique(nags: Iterable<number>): number[] {
	return [...new Set(nags)].sort((a, b) => a - b);
}

function initialCollapsedState(
	initialNags: number[],
): Record<NagCategoryId, boolean> {
	const state: Record<NagCategoryId, boolean> = {
		move_assessment: true,
		positional_eval: true,
		time_trouble: true,
		other: true,
	};
	for (const category of NAG_CATEGORIES) {
		if (
			category.kind === "single" &&
			categoryMembers(category, initialNags).length > 1
		) {
			state[category.id] = false;
		}
	}
	return state;
}

function conflictHint(category: NagCategory, members: number[]): string {
	const glyphs = members.map((n) => nagSymbolStr(n) || `$${n}`).join(", ");
	return `Imported game has multiple ${category.conflictNoun} NAGs (${glyphs}). Click one to keep only it.`;
}

const visibleCategories = NAG_CATEGORIES.filter(
	(category) => category.options.some((option) => hasNagSymbol(option.nag)),
);

export function AnnotationDialog(props: AnnotationDialogProps) {
	const [workingNags, setWorkingNags] = createSignal<number[]>(
		sortedUnique(props.initialNags),
	);
	const [collapsed, setCollapsed] = createSignal<
		Record<NagCategoryId, boolean>
	>(initialCollapsedState(props.initialNags));

	function handleOptionClick(category: NagCategory, nag: number) {
		const current = workingNags();

		if (category.kind === "multi") {
			setWorkingNags(
				current.includes(nag)
					? current.filter((n) => n !== nag)
					: sortedUnique([...current, nag]),
			);
			return;
		}

		// Single-select group: a non-collapsed group holds conflicting NAGs from
		// the import. The first click replaces the whole category with just the
		// clicked NAG and collapses the group to normal single-select behaviour.
		if (!collapsed()[category.id]) {
			setWorkingNags(
				sortedUnique([
					...current.filter(
						(n) =>
							!hasNagSymbol(n) || nagCategoryId(n) !== category.id,
					),
					nag,
				]),
			);
			setCollapsed((prev) => ({ ...prev, [category.id]: true }));
			return;
		}

		// Normal single-select: clicking the active NAG deselects it, clicking
		// another moves the selection (replacing this category's NAGs only).
		if (current.includes(nag)) {
			setWorkingNags(current.filter((n) => n !== nag));
		} else {
			setWorkingNags(
				sortedUnique([
					...current.filter(
						(n) =>
							!hasNagSymbol(n) || nagCategoryId(n) !== category.id,
					),
					nag,
				]),
			);
		}
	}

	function handleKeyDown(e: KeyboardEvent) {
		if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) {
			e.preventDefault();
			props.onSave(workingNags());
		}
	}

	onMount(() => {
		window.addEventListener("keydown", handleKeyDown);
		onCleanup(() => window.removeEventListener("keydown", handleKeyDown));
	});

	return (
		<Modal
			onClose={props.onCancel}
			wide
			class="annotation-dialog"
			ariaLabel={`Edit annotations on ${props.moveLabel}`}
		>
			<h2 class="annotation-dialog__title">
				Edit annotations - {props.moveLabel}
			</h2>
			<div class="annotation-dialog__body">
				<For each={visibleCategories}>
					{(category) => {
						return (
							<NagToggleGroup
								category={category}
								options={optionsForCategory(category)}
								selected={categoryMembers(category, workingNags())}
								conflict={
									category.kind === "single" && !collapsed()[category.id]
								}
								conflictHint={conflictHint(
									category,
									categoryMembers(category, workingNags()),
								)}
								onClick={(nag) => handleOptionClick(category, nag)}
							/>
						);
					}}
				</For>
			</div>
			<div class="annotation-dialog__hint">
				Only annotations with visible symbols can be added here. Other imported
				NAGs are preserved and are removed only by clearing annotations.
			</div>
			<div class="annotation-dialog__actions">
				<Button
					variant="danger"
					disabled={workingNags().length === 0}
					onClick={() => setWorkingNags([])}
				>
					Remove all
				</Button>
				<span class="annotation-dialog__spacer" />
				<Button variant="cancel" onClick={props.onCancel}>
					Cancel
				</Button>
				<Button variant="primary" onClick={() => props.onSave(workingNags())}>
					Save
				</Button>
			</div>
		</Modal>
	);
}
