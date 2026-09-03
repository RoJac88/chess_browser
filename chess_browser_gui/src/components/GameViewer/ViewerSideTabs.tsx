import { type Accessor, createSignal } from "solid-js";
import {
	loadViewerSideTab,
	saveViewerSideTab,
	type ViewerSideTab,
} from "../../utils";
import { TabsBar } from "../ui/TabsBar";

const SIDE_TABS: { id: ViewerSideTab; label: string }[] = [
	{ id: "notation", label: "Notation" },
	{ id: "book", label: "Book" },
	{ id: "training", label: "Training" },
];

interface ViewerSideTabsProps {
	value: ViewerSideTab;
	onChange: (tab: ViewerSideTab) => void;
}

export function ViewerSideTabs(props: ViewerSideTabsProps) {
	return (
		<TabsBar
			value={props.value}
			onChange={(id) => {
				if (id === "notation" || id === "book" || id === "training") {
					props.onChange(id);
				}
			}}
			tabs={SIDE_TABS}
		/>
	);
}

export interface ViewerSideTabState {
	tab: Accessor<ViewerSideTab>;
	setTab: (tab: ViewerSideTab) => void;
}

export function createViewerSideTab(): ViewerSideTabState {
	const [tab, setTab] = createSignal<ViewerSideTab>(loadViewerSideTab());
	const change = (next: ViewerSideTab) => {
		setTab(next);
		saveViewerSideTab(next);
	};
	return { tab, setTab: change };
}
