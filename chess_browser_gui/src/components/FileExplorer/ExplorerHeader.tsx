import type { ExplorerSortConfig } from "../../types";
import "./ExplorerHeader.css";

interface ExplorerHeaderProps {
	sort: ExplorerSortConfig;
	onSort: (key: ExplorerSortConfig["sortBy"]) => void;
}

export function ExplorerHeader(props: ExplorerHeaderProps) {
	const indicator = (key: ExplorerSortConfig["sortBy"]) =>
		props.sort.sortBy === key
			? props.sort.direction === "asc"
				? " ▲"
				: " ▼"
			: "";

	const handleSort = (key: ExplorerSortConfig["sortBy"]) => () =>
		props.onSort(key);

	return (
		<div class="explorer-header">
			<span class="explorer-header__spacer" aria-hidden="true" />
			<button
				type="button"
				class="explorer-header__cell explorer-header__cell--name"
				classList={{
					"explorer-header__cell--active": props.sort.sortBy === "name",
				}}
				onClick={handleSort("name")}
				aria-label="Sort by name"
			>
				Name{indicator("name")}
			</button>
			<button
				type="button"
				class="explorer-header__cell explorer-header__cell--size"
				classList={{
					"explorer-header__cell--active": props.sort.sortBy === "size",
				}}
				onClick={handleSort("size")}
				aria-label="Sort by size"
			>
				Size{indicator("size")}
			</button>
			<button
				type="button"
				class="explorer-header__cell explorer-header__cell--mtime"
				classList={{
					"explorer-header__cell--active": props.sort.sortBy === "mtime",
				}}
				onClick={handleSort("mtime")}
				aria-label="Sort by date modified"
			>
				Date modified{indicator("mtime")}
			</button>
		</div>
	);
}
