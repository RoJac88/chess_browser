import { createSignal, onCleanup, onMount, Show } from "solid-js";
import { clearDbCache, dbCacheInfo, extractError } from "../commands";
import { showError, showSuccess } from "../notify";
import { dropSnapshot, peekCacheStats } from "../stores/dbPaneCache";
import type { DbCacheInfo } from "../types";
import { formatBytes } from "../utils";
import { FileEntryIcon } from "./FileEntryIcon";
import { Button } from "./ui/Button";

interface CacheSectionProps {
	path: string;
	/** True for .cbdb databases, false for plain PGN files. */
	isDatabase: boolean;
}

function CachedBadge(props: { cached: boolean }) {
	return (
		<span
			class="properties-dialog__badge"
			classList={{
				"properties-dialog__badge--success": props.cached,
				"properties-dialog__badge--warning": !props.cached,
			}}
		>
			{props.cached ? "Cached" : "Not cached"}
		</span>
	);
}

/**
 * Properties dialog section for the in-memory caches behind a database:
 * this window's pane snapshot (game pages / parsed PGN) plus the shared
 * backend memo of player and event lists. Byte figures are approximations.
 */
export function CacheSection(props: CacheSectionProps) {
	const [remote, setRemote] = createSignal<DbCacheInfo | null>(null);
	const [localVersion, setLocalVersion] = createSignal(0);
	const [clearing, setClearing] = createSignal(false);

	const refresh = () => {
		return dbCacheInfo(props.path)
			.then(setRemote)
			.catch((e) => {
				// Never silent: a failing info call must be distinguishable
				// from a genuinely empty cache (it would otherwise show
				// "Not cached" while the shared memo holds data).
				console.error("db_cache_info failed", e);
				setRemote(null);
			});
	};
	onMount(() => {
		void refresh();
		// Entity lists fill lazily and can also change from other windows;
		// keep the section live so badges never lag reality.
		const timer = setInterval(() => {
			setLocalVersion((v) => v + 1);
			void refresh();
		}, 1000);
		onCleanup(() => clearInterval(timer));
	});

	// Re-read after clears (dropSnapshot mutates non-reactive state).
	const stats = () => {
		localVersion();
		return peekCacheStats(props.path);
	};

	const totalBytes = () =>
		stats().estimatedBytes + (remote()?.estimatedBytes ?? 0);

	const hasCache = () =>
		stats().present || !!remote()?.playersCached || !!remote()?.eventsCached;

	const handleClear = async () => {
		const freed = totalBytes();
		setClearing(true);
		try {
			dropSnapshot(props.path);
			await clearDbCache(props.path);
			showSuccess(
				"Cache cleared",
				`Freed ~${formatBytes(freed)} of in-memory data.`,
			);
		} catch (e) {
			showError("Could not clear cache", extractError(e).message);
		} finally {
			setLocalVersion((v) => v + 1);
			void refresh();
			setClearing(false);
		}
	};

	return (
		<section class="properties-dialog__collection properties-dialog__collection--full">
			<div class="properties-dialog__collection-header">
				<div>
					<h3>Cache</h3>
					<p>
						In-memory data kept for fast switching — cleared data reloads from
						disk
					</p>
				</div>
				<FileEntryIcon type={props.isDatabase ? "database" : "pgn_file"} />
			</div>
			<Show when={!props.isDatabase}>
				<div class="properties-dialog__table">
					<div class="properties-dialog__table-row">
						<span class="properties-dialog__table-name">Game pages</span>
						<span class="properties-dialog__table-size">
							{stats().pages > 0
								? `${stats().pages} ${
										stats().pages === 1 ? "page" : "pages"
									} · ${stats().rows.toLocaleString()} rows`
								: ""}
							<CachedBadge cached={stats().present} />
						</span>
					</div>
				</div>
			</Show>
			<Show when={props.isDatabase}>
				<div class="properties-dialog__table">
					<div class="properties-dialog__table-row">
						<span class="properties-dialog__table-name">Game pages</span>
						<span class="properties-dialog__table-size">
							{stats().pages > 0
								? `${stats().pages} ${
										stats().pages === 1 ? "page" : "pages"
									} · ${stats().rows.toLocaleString()} rows`
								: ""}
							<CachedBadge cached={stats().present} />
						</span>
					</div>
					<div class="properties-dialog__table-row">
						<span class="properties-dialog__table-name">Players list</span>
						<span class="properties-dialog__table-size">
							{(remote()?.playerEntries ?? 0) > 0
								? `${(remote()?.playerEntries ?? 0).toLocaleString()} names`
								: ""}
							<CachedBadge cached={remote()?.playersCached ?? false} />
						</span>
					</div>
					<div class="properties-dialog__table-row">
						<span class="properties-dialog__table-name">Events list</span>
						<span class="properties-dialog__table-size">
							{(remote()?.eventEntries ?? 0) > 0
								? `${(remote()?.eventEntries ?? 0).toLocaleString()} names`
								: ""}
							<CachedBadge cached={remote()?.eventsCached ?? false} />
						</span>
					</div>
				</div>
			</Show>
			<div class="properties-dialog__collection-footer properties-dialog__actions">
				<span class="properties-dialog__cache-total">
					Estimated total: ~{formatBytes(totalBytes())}
				</span>
				<Button
					onClick={() => void handleClear()}
					disabled={!hasCache() || clearing()}
					title={
						hasCache()
							? "Drops this window's snapshot and the shared players/events memo; open panes reload fresh"
							: "Nothing is cached for this database right now"
					}
				>
					{clearing() ? "Clearing…" : "Clear cache"}
				</Button>
			</div>
		</section>
	);
}
