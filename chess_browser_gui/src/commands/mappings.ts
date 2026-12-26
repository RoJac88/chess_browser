import type {
	FilterDto,
	GameSelectorDto,
	GamesQueryDto,
	SaveGameTagsDto,
	TransferSourceDto,
} from "../bindings";
import type {
	GameFilter,
	GameRecord,
	GameSelector,
	GameTagsView,
	TransferSourceCommand,
} from "./types";

// --- Frontend-to-wire mappings ------------------------------------------------
// The generated bindings take backend DTO shapes. These helpers convert the
// frontend-owned partial/select shapes; omitted keys and nulls are
// equivalent on the wire (backend #[serde(default)]).

export function toFilterDto(filter: GameFilter): FilterDto {
	return {
		player: filter.player ?? null,
		white: filter.white ?? null,
		black: filter.black ?? null,
		ignoreColors: filter.ignoreColors,
		whiteMinElo: filter.whiteMinElo ?? null,
		whiteMaxElo: filter.whiteMaxElo ?? null,
		blackMinElo: filter.blackMinElo ?? null,
		blackMaxElo: filter.blackMaxElo ?? null,
		minRatingDiff: filter.minRatingDiff ?? null,
		maxRatingDiff: filter.maxRatingDiff ?? null,
		event: filter.event ?? null,
		site: filter.site ?? null,
		round: filter.round ?? null,
		results: filter.results ?? null,
		dateFrom: filter.dateFrom ?? null,
		dateTo: filter.dateTo ?? null,
		minMoves: filter.minMoves ?? null,
		maxMoves: filter.maxMoves ?? null,
		ecoFrom: filter.ecoFrom ?? null,
		ecoTo: filter.ecoTo ?? null,
		opening: filter.opening ?? null,
		boardMode: filter.boardMode ?? null,
		boardFen: filter.boardFen ?? null,
		boardPieces: filter.boardPieces ?? null,
	};
}

export function toSelectorDto(selector: GameSelector): GameSelectorDto {
	if (selector.kind === "ids") {
		return { kind: "ids", ids: selector.ids };
	}
	return {
		kind: "allMatching",
		filter: selector.filter ? toFilterDto(selector.filter) : null,
		excludeIds: selector.excludeIds,
	};
}

export function toTransferSourceDto(
	source: TransferSourceCommand,
): TransferSourceDto {
	return {
		sourceKind: source.sourceKind,
		sourcePath: source.sourcePath,
		sourcePane: source.sourcePane,
		sourceIds: source.sourceIds,
		allGames: source.allGames,
		selector: source.selector ? toSelectorDto(source.selector) : null,
		sourceName: source.sourceName,
	};
}

export function toGamesQuery(
	filter: GameFilter,
	offset: number,
	limit: number,
	sortColumn: keyof GameRecord,
	descending: boolean,
	includeTotal = true,
): GamesQueryDto {
	return {
		filter: toFilterDto(filter),
		offset,
		limit,
		sortColumn,
		descending,
		includeTotal,
	};
}

export function toTagsDto(tags: GameTagsView): SaveGameTagsDto {
	return {
		white: tags.white,
		black: tags.black,
		white_elo: tags.white_elo,
		black_elo: tags.black_elo,
		event: tags.event,
		site: tags.site,
		date: tags.date,
		round: tags.round,
		result: tags.result,
		custom_tags: tags.custom_tags,
	};
}
