import { type Accessor, createSignal } from "solid-js";
import { useAction } from "../../actions";
import type { FavoriteEntry, FsEntry } from "../../commands";
import { isGameEntry } from "./gameEntry";

/** Explorer entry selection: single, multi (ctrl), range (shift) and
 * keyboard navigation over the entry list, plus the favorite-list keyboard
 * selection. Owns the selection signals and their action registrations. */
export function useExplorerSelection(options: {
	entries: Accessor<FsEntry[]>;
	favorites: Accessor<FavoriteEntry[]>;
	selectedFavoritePath: Accessor<string | null>;
	setSelectedFavoritePath: (path: string | null) => void;
}) {
	const [selectedIndex, setSelectedIndex] = createSignal<number | null>(null);
	const [selectedIndices, setSelectedIndices] = createSignal<Set<number>>(
		new Set(),
	);
	const [lastExtendedIndex, setLastExtendedIndex] = createSignal<number | null>(
		null,
	);
	const [lastClickedIndex, setLastClickedIndex] = createSignal<number | null>(
		null,
	);

	function clearExplorerSelection() {
		setSelectedIndex(null);
		setSelectedIndices(new Set<number>());
		setLastClickedIndex(null);
		setLastExtendedIndex(null);
	}

	const handleSelect = (index: number) => {
		setSelectedIndex(index);
		setLastClickedIndex(index);
		setLastExtendedIndex(null);
		options.setSelectedFavoritePath(null);
	};

	const handleMultiSelect = (index: number) => {
		setSelectedIndices((prev) => {
			const next = new Set(prev);
			if (next.has(index)) next.delete(index);
			else next.add(index);
			return next;
		});
		setLastClickedIndex(index);
		setLastExtendedIndex(null);
	};

	const handleRangeSelect = (index: number) => {
		const from = lastClickedIndex() ?? index;
		const to = index;
		const start = Math.min(from, to);
		const end = Math.max(from, to);
		const allSelectableIndices: number[] = [];
		for (let i = start; i <= end; i++) {
			const entry = options.entries()[i];
			if (entry && isGameEntry(entry)) {
				allSelectableIndices.push(i);
			}
		}
		setSelectedIndices(new Set(allSelectableIndices));
		setLastExtendedIndex(null);
	};

	const isMultiSelected = (index: number) => selectedIndices().has(index);

	let entryListRef: HTMLDivElement | undefined;

	const explorerOwnsFocus = (e: KeyboardEvent | Event) =>
		(e.target as HTMLElement | null)?.closest(".entry-list") != null;
	const favoritesOwnsFocus = (e: KeyboardEvent | Event) =>
		(e.target as HTMLElement | null)?.closest(".favorites-list") != null;

	const selectNext = () => {
		const current = selectedIndex();
		const items = options.entries();
		if (items.length === 0) return;
		const next = current === null ? 0 : Math.min(current + 1, items.length - 1);
		setSelectedIndex(next);
		setLastClickedIndex(next);
		setLastExtendedIndex(null);
	};
	const selectPrevious = () => {
		const current = selectedIndex();
		const items = options.entries();
		if (items.length === 0) return;
		const next = current === null ? items.length - 1 : Math.max(current - 1, 0);
		setSelectedIndex(next);
		setLastClickedIndex(next);
		setLastExtendedIndex(null);
	};
	const selectFavorite = (direction: "next" | "previous") => {
		const items = options.favorites();
		if (items.length === 0) return;
		const current = items.findIndex(
			(entry) => entry.path === options.selectedFavoritePath(),
		);
		const next =
			current < 0
				? direction === "next"
					? 0
					: items.length - 1
				: direction === "next"
					? Math.min(current + 1, items.length - 1)
					: Math.max(current - 1, 0);
		options.setSelectedFavoritePath(items[next].path);
	};
	const selectTopVisibleEntry = () => {
		const container = entryListRef;
		const items = options.entries();
		if (!container || items.length === 0) {
			container?.focus();
			return;
		}
		const top = container.getBoundingClientRect().top;
		const rows = [...container.querySelectorAll<HTMLElement>(".list-row")];
		const visibleIndex = rows.findIndex(
			(row) => row.getBoundingClientRect().bottom > top,
		);
		handleSelect(visibleIndex >= 0 ? visibleIndex : 0);
		container.focus();
	};
	const extendSelection = (direction: "down" | "up") => {
		const items = options.entries();
		if (items.length === 0) return;
		const anchor = lastClickedIndex();
		if (anchor == null) return;
		const current = lastExtendedIndex() ?? anchor;
		const next =
			direction === "down"
				? Math.min(current + 1, items.length - 1)
				: Math.max(current - 1, 0);
		if (next === current && lastExtendedIndex() != null) return;
		const start = Math.min(anchor, next);
		const end = Math.max(anchor, next);
		const selected = new Set<number>();
		for (let index = start; index <= end; index++) {
			const entry = items[index];
			if (entry && isGameEntry(entry)) {
				selected.add(index);
			}
		}
		setSelectedIndices(selected);
		setLastExtendedIndex(next);
		containerScrollToEntry(next);
	};
	const containerScrollToEntry = (index: number) => {
		entryListRef
			?.querySelectorAll<HTMLElement>(".list-row")
			[index]?.scrollIntoView({ block: "nearest" });
	};
	const selectAll = () => {
		const allDbIndices = new Set<number>();
		const items = options.entries();
		for (let i = 0; i < items.length; i++) {
			if (isGameEntry(items[i])) allDbIndices.add(i);
		}
		setSelectedIndices(allDbIndices);
	};

	useAction({
		id: "explorer.select-next",
		when: explorerOwnsFocus,
		run: selectNext,
	});
	useAction({
		id: "explorer.select-previous",
		when: explorerOwnsFocus,
		run: selectPrevious,
	});
	useAction({
		id: "explorer.favorite-select-next",
		when: favoritesOwnsFocus,
		run: () => selectFavorite("next"),
	});
	useAction({
		id: "explorer.favorite-select-previous",
		when: favoritesOwnsFocus,
		run: () => selectFavorite("previous"),
	});
	useAction({
		id: "explorer.extend-selection-down",
		when: explorerOwnsFocus,
		run: () => extendSelection("down"),
	});
	useAction({
		id: "explorer.extend-selection-up",
		when: explorerOwnsFocus,
		run: () => extendSelection("up"),
	});
	useAction({
		id: "explorer.clear-selection",
		when: explorerOwnsFocus,
		run: clearExplorerSelection,
	});
	useAction({
		id: "explorer.select-all",
		when: explorerOwnsFocus,
		run: selectAll,
	});

	return {
		selectedIndex,
		setSelectedIndex,
		selectedIndices,
		setSelectedIndices,
		lastClickedIndex,
		setLastClickedIndex,
		lastExtendedIndex,
		setLastExtendedIndex,
		clearExplorerSelection,
		handleSelect,
		handleMultiSelect,
		handleRangeSelect,
		isMultiSelected,
		selectTopVisibleEntry,
		explorerOwnsFocus,
		favoritesOwnsFocus,
		/** Bind the DOM ref used for focus lookup and scroll-into-view. */
		setEntryListRef: (el: HTMLDivElement) => {
			entryListRef = el;
		},
	};
}

export type ExplorerSelection = ReturnType<typeof useExplorerSelection>;
