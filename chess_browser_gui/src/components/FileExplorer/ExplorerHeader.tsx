import type { ExplorerSortConfig } from "../../commands";
import "./ExplorerHeader.css";

interface ExplorerHeaderProps {
	sort: ExplorerSortConfig;
	onSort: (key: ExplorerSortConfig["sortBy"]) => void;
}

const HEADER_COLS: {
	key: ExplorerSortConfig["sortBy"];
	label: string;
	className: string;
}[] = [
	{ key: "name", label: "Name", className: "explorer-header__cell--name" },
	{ key: "size", label: "Size", className: "explorer-header__cell--size" },
	{
		key: "mtime",
		label: "Date modified",
		className: "explorer-header__cell--mtime",
	},
];

export function ExplorerHeader(props: ExplorerHeaderProps) {
	return (
		<div class="explorer-header">
			<span class="explorer-header__spacer" aria-hidden="true" />
			{HEADER_COLS.map((col) => (
				<button
					type="button"
					class={`explorer-header__cell ${col.className}`}
					classList={{
						"explorer-header__cell--active": props.sort.sortBy === col.key,
					}}
					onClick={() => props.onSort(col.key)}
					aria-label={`Sort by ${col.label.toLowerCase()}`}
				>
					{col.label}
					{props.sort.sortBy === col.key
						? props.sort.direction === "asc"
							? " ▲"
							: " ▼"
						: ""}
				</button>
			))}
		</div>
	);
}
