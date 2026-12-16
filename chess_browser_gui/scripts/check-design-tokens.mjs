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
//
// A justified exception is a comment directly above the declaration:
//   /* design-tokens-ignore: <why this one must differ> */
//
// The deprecated --font-size-2xs/xs/sm/lg tokens still have legacy uses.
// They are capped at LEGACY_FONT_SIZE_BASELINE: new code must use the role
// tokens, and the cap is lowered as old rules are migrated.

import { readdirSync, readFileSync } from "node:fs";
import { join, relative } from "node:path";
import { fileURLToPath } from "node:url";

const LEGACY_FONT_SIZE_BASELINE = 110;

const root = fileURLToPath(new URL("..", import.meta.url));
const srcDir = join(root, "src");
const EXEMPT = new Set(["src/theme.css"]);

const LEGACY_TOKEN = /var\(--font-size-(?:2xs|xs|sm|lg)\)/g;
const RAW_DURATION = /(?<![\w-])\d*\.?\d+m?s\b/;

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

const rules = {
	"font-size": (v) =>
		v === "inherit" ||
		/var\(--(?:text-[a-z]+|font-size-[a-z0-9]+)\)/.test(v) ||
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

const DECLARATION =
	/(?<![\w-])(font-size|font-family|letter-spacing|transition|transition-duration)\s*:\s*([^;}]+)/g;

const problems = [];
let legacyCount = 0;

for (const file of cssFiles(srcDir)) {
	const rel = relative(root, file).split("\\").join("/");
	if (EXEMPT.has(rel)) continue;
	const text = readFileSync(file, "utf8");
	const masked = maskComments(text);
	legacyCount += (masked.match(LEGACY_TOKEN) ?? []).length;

	for (const match of masked.matchAll(DECLARATION)) {
		const [, property, rawValue] = match;
		const value = rawValue.trim().replace(/\s*!important$/, "");
		const verdict = rules[property](value);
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

if (legacyCount > LEGACY_FONT_SIZE_BASELINE) {
	problems.push(
		`deprecated --font-size-2xs/xs/sm/lg used ${legacyCount} times (cap ${LEGACY_FONT_SIZE_BASELINE}): use the --text-* role tokens in new rules`,
	);
}

if (problems.length > 0) {
	console.error(
		`Design-token check failed (see "Design rules" in AGENTS.md):\n${problems.map((p) => `  ${p}`).join("\n")}`,
	);
	process.exit(1);
}
if (legacyCount < LEGACY_FONT_SIZE_BASELINE) {
	console.log(
		`Design tokens ok. Legacy --font-size-* uses dropped to ${legacyCount}: lower LEGACY_FONT_SIZE_BASELINE in scripts/check-design-tokens.mjs to ${legacyCount}.`,
	);
} else {
	console.log("Design tokens ok.");
}
