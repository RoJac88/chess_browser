import { For, Show } from "solid-js";
import type { GamesFileStats, StorageEntry } from "../commands";
import { formatBytes, pluralize } from "../utils";
import "./StorageBreakdown.css";

const STORAGE_COLORS: Record<string, string> = {
	"games.dat": "var(--color-accent)",
	"games.idx": "var(--color-info)",
	"metadata.db": "var(--color-warning)",
	positions: "var(--color-success)",
	mask: "var(--color-text-comment)",
};

const FALLBACK_COLORS = [
	"var(--color-nag-interesting)",
	"var(--color-error)",
	"var(--color-text-muted)",
];

interface StorageSegment {
	name: string;
	sizeBytes: number;
	color: string;
	percent: number;
	dashArray: string;
	dashOffset: number;
}

interface StorageBreakdownProps {
	entries: StorageEntry[];
	/** Record stats from the deep checks; `null` until they land. */
	gamesFile: GamesFileStats | null;
}

function formatPercent(percent: number): string {
	return percent >= 10 ? `${Math.round(percent)}%` : `${percent.toFixed(1)}%`;
}

export function StorageBreakdown(props: StorageBreakdownProps) {
	const total = () => props.entries.reduce((sum, e) => sum + e.sizeBytes, 0);

	const coloredEntries = () =>
		props.entries.map((entry, i) => ({
			...entry,
			color:
				STORAGE_COLORS[entry.name] ??
				FALLBACK_COLORS[i % FALLBACK_COLORS.length],
		}));

	const segments = (): StorageSegment[] => {
		const visible = coloredEntries().filter((e) => e.sizeBytes > 0);
		const grand = total();
		let cumulative = 0;
		return visible.map((entry) => {
			const percent = grand > 0 ? (entry.sizeBytes / grand) * 100 : 0;
			const segment: StorageSegment = {
				name: entry.name,
				sizeBytes: entry.sizeBytes,
				color: entry.color,
				percent,
				dashArray: `${percent} ${Math.max(0, 100 - percent)}`,
				dashOffset: 25 - cumulative,
			};
			cumulative += percent;
			return segment;
		});
	};

	const gamesFile = (): GamesFileStats | null =>
		props.gamesFile !== null && props.gamesFile.records > 0
			? props.gamesFile
			: null;

	const ariaLabel = () =>
		`Storage breakdown: ${segments()
			.map((s) => `${s.name} ${formatPercent(s.percent)}`)
			.join(", ")}`;

	return (
		<div class="storage-breakdown">
			<div
				class="storage-breakdown__chart"
				title={`${formatBytes(total())} accounted for`}
			>
				<svg
					viewBox="0 0 42 42"
					class="storage-breakdown__donut"
					role="img"
					aria-label={ariaLabel()}
				>
					<circle
						class="storage-breakdown__track"
						cx="21"
						cy="21"
						r="15.9155"
					/>
					<For each={segments()}>
						{(segment) => (
							<circle
								class="storage-breakdown__segment"
								cx="21"
								cy="21"
								r="15.9155"
								style={{
									stroke: segment.color,
									"stroke-dasharray": segment.dashArray,
									"stroke-dashoffset": `${segment.dashOffset}`,
								}}
							>
								<title>{`${segment.name} · ${formatBytes(segment.sizeBytes)} (${formatPercent(segment.percent)})`}</title>
							</circle>
						)}
					</For>
				</svg>
				<div class="storage-breakdown__center">
					<span class="storage-breakdown__total">{formatBytes(total())}</span>
					<span class="storage-breakdown__total-label">on disk</span>
				</div>
			</div>
			<div class="storage-breakdown__legend">
				<For each={coloredEntries()}>
					{(entry) => (
						<div class="storage-breakdown__legend-row">
							<span
								class="storage-breakdown__swatch"
								style={{ background: entry.color }}
							/>
							<span class="storage-breakdown__name">{entry.name}</span>
							<span class="storage-breakdown__size">
								{formatBytes(entry.sizeBytes)}
							</span>
							<span class="storage-breakdown__percent">
								{total() > 0 && entry.sizeBytes > 0
									? formatPercent((entry.sizeBytes / total()) * 100)
									: "—"}
							</span>
						</div>
					)}
				</For>
			</div>
			<Show when={gamesFile()}>
				{(g) => (
					<div class="storage-breakdown__records">
						<div class="storage-breakdown__records-header">
							<span>Game records</span>
							<span>{formatBytes(g().recordBytes / g().records)} per game</span>
						</div>
						<p class="storage-breakdown__records-note">
							{g().records.toLocaleString()} {pluralize(g().records, "record")}{" "}
							in {formatBytes(g().recordBytes)}
							<Show when={g().customStartRecords > 0}>
								{" "}
								· {g().customStartRecords.toLocaleString()} from a custom
								starting position
							</Show>
						</p>
						<Show when={g().reclaimableBytes > 0}>
							<p class="storage-breakdown__records-note">
								{formatBytes(g().reclaimableBytes)} left behind by edits. Vacuum
								reclaims it.
							</p>
						</Show>
					</div>
				)}
			</Show>
		</div>
	);
}
