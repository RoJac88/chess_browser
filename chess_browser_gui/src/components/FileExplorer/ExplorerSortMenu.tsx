import { For } from "solid-js";
import type { ExplorerSortBy, ExplorerSortConfig } from "../../commands";
import { ArrowDownIcon, ArrowUpIcon, RefreshIcon, SortIcon } from "../icons";

const SORT_OPTIONS: [ExplorerSortBy, string][] = [
	["name", "Name"],
	["type", "Type"],
	["size", "Size"],
	["mtime", "Date modified"],
];

export function ExplorerSortMenu(props: {
	sortConfig: ExplorerSortConfig;
	onRefresh: () => void;
	onSortBy: (sortBy: ExplorerSortBy) => void;
	onDirection: (dir: "asc" | "desc") => void;
}) {
	return (
		<>
			<button
				type="button"
				class="context-menu__item"
				onClick={props.onRefresh}
			>
				<span class="context-menu__item-icon">
					<RefreshIcon size={14} />
				</span>
				<span class="context-menu__item-label">Refresh</span>
			</button>
			<div class="context-menu__separator" />
			<For each={SORT_OPTIONS}>
				{([sortBy, label]) => (
					<button
						type="button"
						class="context-menu__item"
						onClick={() => props.onSortBy(sortBy)}
					>
						<span class="context-menu__item-icon">
							<SortIcon size={14} />
						</span>
						<span class="context-menu__item-label">
							{props.sortConfig.sortBy === sortBy ? "[x] " : "    "}Sort by{" "}
							{label}
						</span>
					</button>
				)}
			</For>
			<div class="context-menu__separator" />
			<button
				type="button"
				class="context-menu__item"
				onClick={() => props.onDirection("asc")}
			>
				<span class="context-menu__item-icon">
					<ArrowUpIcon size={14} />
				</span>
				<span class="context-menu__item-label">
					{props.sortConfig.direction === "asc" ? "[x] " : "    "}Ascending
				</span>
			</button>
			<button
				type="button"
				class="context-menu__item"
				onClick={() => props.onDirection("desc")}
			>
				<span class="context-menu__item-icon">
					<ArrowDownIcon size={14} />
				</span>
				<span class="context-menu__item-label">
					{props.sortConfig.direction === "desc" ? "[x] " : "    "}Descending
				</span>
			</button>
		</>
	);
}
