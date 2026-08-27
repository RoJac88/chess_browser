import type { DrawShape } from "@lichess-org/chessground/draw";
import type { Key } from "@lichess-org/chessground/types";
import type { CommentTag } from "../types";

const TAG_CIRCLES = "%csl";
const TAG_ARROWS = "%cal";
const COLORS = new Set(["R", "G", "B", "Y"]);
const BRUSHES: Record<string, string> = {
	R: "red",
	G: "green",
	B: "blue",
	Y: "yellow",
};
const COLOR_CODES: Record<string, string> = {
	red: "R",
	green: "G",
	blue: "B",
	yellow: "Y",
};

function validKey(value: string): value is Key {
	return /^[a-h][1-8]$/.test(value);
}

function parseShapes(value: string, arrow: boolean): DrawShape[] {
	const shapes: DrawShape[] = [];
	for (const token of value.split(",")) {
		const item = token.trim();
		const shapePattern = arrow
			? /^[RGBY][a-h][1-8][a-h][1-8]$/
			: /^[RGBY][a-h][1-8]$/;
		if (!shapePattern.test(item)) continue;
		const color = item[0];
		if (!color || !COLORS.has(color)) continue;

		const orig = item.slice(1, 3);
		const dest = arrow ? item.slice(3, 5) : undefined;
		if (!validKey(orig) || (arrow && (!dest || !validKey(dest)))) continue;
		shapes.push({
			orig: orig as Key,
			dest: dest as Key | undefined,
			brush: BRUSHES[color],
		});
	}
	return shapes;
}

export function tagsToDrawingShapes(tags: CommentTag[]): DrawShape[] {
	const shapes: DrawShape[] = [];
	for (const tag of tags) {
		if (tag.key === TAG_CIRCLES) shapes.push(...parseShapes(tag.value, false));
		if (tag.key === TAG_ARROWS) shapes.push(...parseShapes(tag.value, true));
	}
	return shapes;
}

function shapeToken(shape: DrawShape): string | null {
	if (!shape.brush || !validKey(shape.orig)) return null;
	const color = COLOR_CODES[shape.brush];
	if (!color) return null;
	if (shape.dest) {
		return validKey(shape.dest) ? `${color}${shape.orig}${shape.dest}` : null;
	}
	return `${color}${shape.orig}`;
}

export function drawingShapesToTags(
	shapes: DrawShape[],
	previous: CommentTag[],
): CommentTag[] {
	const circles: string[] = [];
	const arrows: string[] = [];
	for (const shape of shapes) {
		const token = shapeToken(shape);
		if (!token) continue;
		if (shape.dest) arrows.push(token);
		else circles.push(token);
	}

	const drawing = new Map<string, string>();
	if (circles.length) drawing.set(TAG_CIRCLES, circles.join(","));
	if (arrows.length) drawing.set(TAG_ARROWS, arrows.join(","));

	return [
		...previous.filter(
			(tag) => tag.key !== TAG_CIRCLES && tag.key !== TAG_ARROWS,
		),
		...Array.from(drawing, ([key, value]) => ({ key, value })),
	];
}
