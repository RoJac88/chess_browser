import { TabsBar } from "../ui/TabsBar";

export type DatabaseTab = "games" | "players" | "events";

interface DatabaseTabsProps {
	value: DatabaseTab;
	onChange: (tab: DatabaseTab) => void;
}

const TABS: { id: DatabaseTab; label: string }[] = [
	{ id: "games", label: "Games" },
	{ id: "players", label: "Players" },
	{ id: "events", label: "Events" },
];

export function DatabaseTabs(props: DatabaseTabsProps) {
	return (
		<TabsBar
			value={props.value}
			onChange={(tab) => props.onChange(tab as DatabaseTab)}
			tabs={TABS}
		/>
	);
}
