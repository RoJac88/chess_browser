#!/usr/bin/env node
// Signs hand-built packages and writes the files the in-app updater needs
// (see doc/releasing.md):
//
//   pnpm -C chess_browser_gui release:prepare <folder> [--notes <text file>]
//
// <folder> holds the packages of the version in tauri.conf.json, named as in
// PACKAGES. The script adds latest.json and SHA256SUMS.txt to it.
//
// The signing key is read from $TAURI_SIGNING_PRIVATE_KEY_PATH, by default
// ~/.tauri/chess_browser.key. The password is asked for once, unless
// $TAURI_SIGNING_PRIVATE_KEY_PASSWORD is set (empty for a key without one).
//
// Every signature is checked here against the public key compiled into the
// app. The Tauri CLI signs with any key, and an update signed with the wrong
// one is refused by every installed copy.

import { spawnSync } from "node:child_process";
import { createHash, createPublicKey, verify } from "node:crypto";
import {
	existsSync,
	readdirSync,
	readFileSync,
	rmSync,
	writeFileSync,
} from "node:fs";
import { homedir } from "node:os";
import { join, resolve } from "node:path";
import { createInterface } from "node:readline";
import { Writable } from "node:stream";
import { fileURLToPath, pathToFileURL } from "node:url";
import { parseArgs } from "node:util";

const guiDir = fileURLToPath(new URL("..", import.meta.url));

/**
 * The packages of a release and the latest.json platforms each one serves.
 * An installed copy looks for its own package type first. Copies built from
 * source have no type and read the plain `os-arch` entry, only to learn the
 * version: the app never installs an update over them.
 */
const PACKAGES = [
	{
		file: (v) => `chess-browser_${v}_linux_x86_64.AppImage`,
		platforms: ["linux-x86_64-appimage", "linux-x86_64"],
	},
	{
		file: (v) => `chess-browser_${v}_linux_amd64.deb`,
		platforms: ["linux-x86_64-deb"],
	},
	{
		file: (v) => `chess-browser_${v}_linux_x86_64.rpm`,
		platforms: ["linux-x86_64-rpm"],
	},
	{
		file: (v) => `chess-browser_${v}_windows_x64-setup.exe`,
		platforms: ["windows-x86_64-nsis", "windows-x86_64"],
	},
	{
		file: (v) => `chess-browser_${v}_windows_x64.msi`,
		platforms: ["windows-x86_64-msi"],
	},
];

function fail(message) {
	console.error(`error: ${message}`);
	process.exit(1);
}

/** Splits a base64-wrapped minisign file (.pub or .sig) into its lines. */
function minisignLines(wrapped) {
	return Buffer.from(wrapped.trim(), "base64").toString("utf8").split("\n");
}

function parsePublicKey(wrapped) {
	// "Ed", 8-byte key id, 32-byte Ed25519 key.
	const raw = Buffer.from(minisignLines(wrapped)[1] ?? "", "base64");
	if (raw.length !== 42) throw new Error("the public key is malformed");
	const spkiPrefix = Buffer.from("302a300506032b6570032100", "hex");
	return {
		keyId: raw.subarray(2, 10),
		key: createPublicKey({
			key: Buffer.concat([spkiPrefix, raw.subarray(10)]),
			format: "der",
			type: "spki",
		}),
	};
}

/** Throws unless `signature` is what the app will accept for `data`: the
 * checks of tauri-plugin-updater with `requireSignedVersion`. */
export function verifySignature(data, signature, publicKey, version) {
	const { keyId, key } = parsePublicKey(publicKey);
	const [, signatureLine, commentLine, globalLine] = minisignLines(signature);
	// "ED" (Ed25519 over a BLAKE2b hash), 8-byte key id, 64-byte signature.
	const raw = Buffer.from(signatureLine ?? "", "base64");
	if (raw.length !== 74 || raw.toString("latin1", 0, 2) !== "ED")
		throw new Error("the signature is malformed");
	if (!raw.subarray(2, 10).equals(keyId))
		throw new Error(
			"it was signed with a different key than the public key in tauri.conf.json",
		);
	const hash = createHash("blake2b512").update(data).digest();
	if (!verify(null, hash, key, raw.subarray(10)))
		throw new Error("the signature does not match the file");

	const comment = (commentLine ?? "").replace(/^trusted comment: /, "");
	const signed = Buffer.concat([raw.subarray(10), Buffer.from(comment)]);
	if (!verify(null, signed, key, Buffer.from(globalLine ?? "", "base64")))
		throw new Error("the signature's comment was altered");
	if (!comment.split("\t").includes(`version:${version}`))
		throw new Error(`the signature is not for version ${version}`);
}

function askPassword() {
	return new Promise((done) => {
		process.stdout.write("Signing key password (empty if none): ");
		const silent = new Writable({ write: (_chunk, _enc, next) => next() });
		const prompt = createInterface({
			input: process.stdin,
			output: silent,
			terminal: true,
		});
		prompt.question("", (answer) => {
			prompt.close();
			process.stdout.write("\n");
			done(answer);
		});
	});
}

/** Signs `path` with the Tauri CLI and returns the signature. */
function sign(path, { keyPath, password, version }) {
	const run = spawnSync(
		"pnpm",
		["exec", "tauri", "signer", "sign", "--app-version", version, path],
		{
			cwd: guiDir,
			encoding: "utf8",
			env: {
				...process.env,
				TAURI_SIGNING_PRIVATE_KEY_PATH: keyPath,
				TAURI_SIGNING_PRIVATE_KEY_PASSWORD: password,
			},
		},
	);
	if (run.status !== 0)
		fail(
			`could not sign ${path}\n${run.stdout ?? ""}${run.stderr ?? run.error}`,
		);
	const signaturePath = `${path}.sig`;
	const signature = readFileSync(signaturePath, "utf8").trim();
	// latest.json carries the signature; the release does not need the file.
	rmSync(signaturePath);
	return signature;
}

async function main() {
	let args;
	try {
		args = parseArgs({
			// `pnpm run` hands a literal "--" separator through.
			args: process.argv.slice(2).filter((arg) => arg !== "--"),
			allowPositionals: true,
			options: { notes: { type: "string" } },
		});
	} catch (error) {
		fail(error.message);
	}
	if (args.positionals.length !== 1)
		fail("usage: release:prepare <folder> [--notes <text file>]");
	// pnpm runs scripts from the package folder; paths are the caller's.
	const callerDir = process.env.INIT_CWD ?? process.cwd();
	const folder = resolve(callerDir, args.positionals[0]);
	if (!existsSync(folder)) fail(`${folder} does not exist`);

	const config = JSON.parse(
		readFileSync(join(guiDir, "src-tauri/tauri.conf.json"), "utf8"),
	);
	const { version } = config;
	const { pubkey, endpoints } = config.plugins.updater;
	if (!pubkey)
		fail(
			"plugins.updater.pubkey in tauri.conf.json is empty. Create the signing key first (doc/releasing.md) and build the packages again.",
		);

	const files = PACKAGES.map((entry) => entry.file(version));
	const missing = files.filter((file) => !existsSync(join(folder, file)));
	if (missing.length > 0)
		fail(`missing in ${folder}:\n  ${missing.join("\n  ")}`);

	const keyPath = resolve(
		callerDir,
		process.env.TAURI_SIGNING_PRIVATE_KEY_PATH ??
			join(homedir(), ".tauri/chess_browser.key"),
	);
	if (!existsSync(keyPath)) fail(`there is no signing key at ${keyPath}`);
	const notes = args.values.notes
		? readFileSync(resolve(callerDir, args.values.notes), "utf8").trim()
		: "";
	const password =
		process.env.TAURI_SIGNING_PRIVATE_KEY_PASSWORD ?? (await askPassword());

	const downloads = endpoints[0].replace(
		"/latest/download/latest.json",
		`/download/v${version}`,
	);
	const platforms = {};
	for (const [index, file] of files.entries()) {
		const path = join(folder, file);
		const signature = sign(path, { keyPath, password, version });
		try {
			verifySignature(readFileSync(path), signature, pubkey, version);
		} catch (error) {
			fail(`installed copies would refuse ${file}: ${error.message}`);
		}
		for (const platform of PACKAGES[index].platforms)
			platforms[platform] = { signature, url: `${downloads}/${file}` };
		console.log(`signed ${file}`);
	}

	const manifest = {
		version,
		...(notes && { notes }),
		pub_date: new Date().toISOString(),
		platforms,
	};
	writeFileSync(
		join(folder, "latest.json"),
		`${JSON.stringify(manifest, null, 2)}\n`,
	);

	// The command-line tool's archives are not updated by the app, but share
	// the release and its checksums.
	const archives = readdirSync(folder).filter((file) =>
		file.startsWith(`chess-browser-cli_${version}_`),
	);
	const checksums = [...archives, ...files].sort().map((file) => {
		const hash = createHash("sha256").update(readFileSync(join(folder, file)));
		return `${hash.digest("hex")}  ${file}\n`;
	});
	writeFileSync(join(folder, "SHA256SUMS.txt"), checksums.join(""));

	console.log(`wrote latest.json and SHA256SUMS.txt in ${folder}`);
	if (!notes)
		console.log("note: without --notes, the update dialog shows no summary");
	console.log(
		`Upload everything to a draft release tagged v${version} and publish it when it is complete.`,
	);
}

if (import.meta.url === pathToFileURL(process.argv[1]).href) await main();
