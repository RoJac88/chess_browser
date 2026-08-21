export type WindowKind = "main" | "database" | "game";

export function getWindowKind(): WindowKind {
	const params = new URLSearchParams(window.location.search);
	if (params.get("game") || params.get("new") === "1") return "game";
	if (params.get("db") || params.get("format") === "clipboard")
		return "database";
	return "main";
}
