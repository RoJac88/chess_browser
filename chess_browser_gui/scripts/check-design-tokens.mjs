#!/usr/bin/env node
// Design-token guard for the GUI stylesheets (part of `pnpm check`).
//
// Typography and motion must come from the tokens in src/theme.css, so the
// app keeps one type scale however many people (or models) edit it. Rules:
//
//   font-size        a var(--text-*) role token (or calc() over one), or inherit
//   font-family      var(--font-family*) or inherit
//   letter-spacing   var(--letter-spacing-*), 0 or normal
//   transition       durations from var(--duration-*)
//   padding, margin, gap
//                    lengths from var(--spacing-*), or 0 / 1px hairline nudges
//   border-radius    var(--border-radius-sm|(none)|lg|full), or 0 / 1px
//
// Percentages, auto and other relative units are layout, not spacing, so
// only raw px/rem/em lengths count; calc() over tokens is fine.
//
// A justified exception is a comment directly above the declaration:
//   /* design-tokens-ignore: <why this one must differ> */
//
// --font-size-base is the user's scale setting, read only by the role tokens
// in theme.css; the old --font-size-2xs/xs/sm/lg tokens are gone. Neither may
// be used directly (an undefined var() would silently inherit).

import { readdirSync, readFileSync } from "node:fs";
import { join, relative } from "node:path";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("..", import.meta.url));
const srcDir = join(root, "src");
const EXEMPT = new Set(["src/theme.css"]);

const RAW_DURATION = /(?<![\w-])\d*\.?\d+m?s\b/;
const RAW_LENGTH = /(?<![\w.-])-?(\d*\.?\d+)(?:px|rem|em)\b/g;

function cssFiles(dir) {
	return readdirSync(dir, { withFileTypes: true }).flatMap((entry) => {
		const path = join(dir, entry.name);
		if (entry.isDirectory()) return cssFiles(path);
		return entry.name.endsWith(".css") ? [path] : [];
	});
}

/** Blanks comment bodies (keeping offsets) so commented-out code is ignored. */
function maskComments(text) {
	return text.replace(/\/\*[\s\S]*?\*\//g, (c) => c.replace(/[^\n]/g, " "));
}

function stripVars(value) {
	// var() may nest (fallbacks); peel innermost calls until none remain.
	let previous;
	let out = value;
	do {
		previous = out;
		out = out.replace(/var\([^()]*\)/g, "");
	} while (out !== previous);
	return out;
}

/** True when every raw length left after removing var() is 0 or a 1px nudge. */
function onlyHairlines(value) {
	return [...stripVars(value).matchAll(RAW_LENGTH)].every(
		([raw, n]) => Number(n) === 0 || /^-?1px$/.test(raw),
	);
}

const SPACING = (v) =>
	onlyHairlines(v) ||
	"use var(--spacing-2xs|xs|sm|md|lg|xl) (calc() over one for multiples)";
const RADIUS = (v) =>
	onlyHairlines(v) ||
	"use var(--border-radius-sm), var(--border-radius), var(--border-radius-lg) or var(--border-radius-full)";

const rules = {
	"font-size": (v) =>
		v === "inherit" ||
		(/var\(--text-[a-z]+\)/.test(v) && !/var\(--font-size-/.test(v)) ||
		"use a role token: var(--text-caption|body|heading|title|display)",
	"font-family": (v) =>
		v === "inherit" ||
		/^var\(--font-family(?:-[a-z]+)?\)$/.test(v) ||
		"use var(--font-family) or var(--font-family-mono)",
	"letter-spacing": (v) =>
		v === "0" ||
		v === "normal" ||
		/^var\(--letter-spacing-[a-z]+\)$/.test(v) ||
		"use var(--letter-spacing-overline) or var(--letter-spacing-caption)",
	transition: (v) =>
		!RAW_DURATION.test(stripVars(v)) ||
		"use var(--duration-fast|normal|slow) for timings",
	"transition-duration": (v) =>
		!RAW_DURATION.test(stripVars(v)) || "use var(--duration-*)",
};

function ruleFor(property) {
	if (rules[property]) return rules[property];
	return property.endsWith("radius") ? RADIUS : SPACING;
}

const DECLARATION =
	/(?<![\w-])(font-size|font-family|letter-spacing|transition|transition-duration|(?:padding|margin)(?:-(?:top|right|bottom|left|inline|block)(?:-(?:start|end))?)?|(?:row-|column-)?gap|border(?:-(?:top|bottom|start|end)-(?:left|right|start|end))?-radius)\s*:\s*([^;}]+)/g;

const problems = [];

for (const file of cssFiles(srcDir)) {
	const rel = relative(root, file).split("\\").join("/");
	if (EXEMPT.has(rel)) continue;
	const text = readFileSync(file, "utf8");
	const masked = maskComments(text);

	for (const match of masked.matchAll(DECLARATION)) {
		const [, property, rawValue] = match;
		const value = rawValue.trim().replace(/\s*!important$/, "");
		const verdict = ruleFor(property)(value);
		if (verdict === true) continue;

		// Text between the previous declaration/brace and this one (boundaries
		// found in the masked text, so a ";" inside a comment doesn't count).
		// Only comments starting on their own line in that gap are honored,
		// not one trailing the previous declaration.
		const maskedBefore = masked.slice(0, match.index);
		const start =
			Math.max(
				maskedBefore.lastIndexOf(";"),
				maskedBefore.lastIndexOf("{"),
				maskedBefore.lastIndexOf("}"),
			) + 1;
		const gap = text.slice(start, match.index);
		const ownLines = gap.slice(gap.indexOf("\n") + 1);
		if (gap.includes("\n") && /design-tokens-ignore:\s*\S/.test(ownLines)) {
			continue;
		}

		const line = maskedBefore.split("\n").length;
		problems.push(`${rel}:${line}: ${property}: ${value} — ${verdict}`);
	}
}

if (problems.length > 0) {
	console.error(
		`Design-token check failed (see "Design rules" in AGENTS.md):\n${problems.map((p) => `  ${p}`).join("\n")}`,
	);
	process.exit(1);
}
console.log("Design tokens ok.");
