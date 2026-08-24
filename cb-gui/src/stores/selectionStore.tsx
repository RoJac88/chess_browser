import { createContext, createSignal, type JSX, useContext } from "solid-js";

export interface SelectionStoreValue {
	selection: () => Set<number>;
	setSelection: (
		value: Set<number> | ((prev: Set<number>) => Set<number>),
	) => void;
	lastClickedIndex: () => number | null;
	setLastClickedIndex: (value: number | null) => void;
	handleSelectionChange: (
		keys: Set<number>,
		lastClicked: number | null,
	) => void;
	clearSelection: () => void;
}

const SelectionContext = createContext<SelectionStoreValue>();

export function useSelection(): SelectionStoreValue {
	const ctx = useContext(SelectionContext);
	if (!ctx)
		throw new Error("useSelection must be used within a SelectionProvider");
	return ctx;
}

export function createSelectionStore(): SelectionStoreValue {
	const [selection, setSelection] = createSignal<Set<number>>(new Set());
	const [lastClickedIndex, setLastClickedIndex] = createSignal<number | null>(
		null,
	);

	const handleSelectionChange = (
		keys: Set<number>,
		lastClicked: number | null,
	) => {
		setSelection(keys);
		setLastClickedIndex(lastClicked);
	};

	const clearSelection = () => {
		setSelection(new Set<number>());
		setLastClickedIndex(null);
	};

	return {
		selection,
		setSelection,
		lastClickedIndex,
		setLastClickedIndex,
		handleSelectionChange,
		clearSelection,
	};
}

export function SelectionProvider(props: {
	store: SelectionStoreValue;
	children: JSX.Element;
}) {
	return (
		<SelectionContext.Provider value={props.store}>
			{props.children}
		</SelectionContext.Provider>
	);
}
