import { describe, expect, it } from "vitest";
import {
	getCrosstableParams,
	getDatabaseWindowParams,
	getGameViewerParams,
	getWindowKind,
} from "./location";

describe("window kinds", () => {
	it("tells a crosstable window from a database window", () => {
		const search = "?db=%2Fhome%2Fa.pgn&crosstable=0&format=pgn";
		expect(getWindowKind(search)).toBe("crosstable");
		expect(getCrosstableParams(search)).toEqual({
			dbPath: "/home/a.pgn",
			gameId: 0,
			format: "pgn",
		});
		expect(getDatabaseWindowParams(search)).toBeNull();
		expect(getGameViewerParams(search)).toBeNull();
	});

	it("keeps the other windows as they are", () => {
		expect(getWindowKind("")).toBe("main");
		expect(getWindowKind("?db=a.cbdb")).toBe("database");
		expect(getWindowKind("?db=a.cbdb&game=3")).toBe("game");
		expect(getCrosstableParams("?db=a.cbdb&game=3")).toBeNull();
	});
});
