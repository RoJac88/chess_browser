import { showError } from "../notify";
import type { CommandError } from "./types";

export function extractError(e: unknown): CommandError {
	if (e != null && typeof e === "object") {
		const obj = e as Record<string, unknown>;
		if (typeof obj.message === "string") {
			return {
				code: typeof obj.code === "string" ? obj.code : "error",
				message: obj.message,
			};
		}
	}
	return {
		code: "error",
		message: typeof e === "string" ? e : String(e ?? "Unknown error"),
	};
}

interface RequestOptions {
	silent?: boolean;
}

type CommandResult<T> =
	| { status: "ok"; data: T }
	| { status: "error"; error: CommandError };

/** Unwraps a generated command's ok/error envelope; non-`silent` failures
 * toast before rethrowing the normalized CommandError. Transport-level
 * throws (thrown Error instances, which typedError rethrows) are normalized
 * the same way, preserving the old request() catch-all contract. */
export async function fromResult<T>(
	result: Promise<CommandResult<T>>,
	opts?: RequestOptions,
): Promise<T> {
	let r: CommandResult<T>;
	try {
		r = await result;
	} catch (e) {
		const err = extractError(e);
		if (!opts?.silent) {
			showError("Error", err.message);
		}
		throw err;
	}
	if (r.status === "error") {
		const err = extractError(r.error);
		if (!opts?.silent) {
			showError("Error", err.message);
		}
		throw err;
	}
	return r.data;
}

/** Same toast-and-rethrow contract for infallible commands, whose generated
 * bindings return the raw invoke promise. */
export async function fromRaw<T>(
	promise: Promise<T>,
	opts?: RequestOptions,
): Promise<T> {
	try {
		return await promise;
	} catch (e) {
		const err = extractError(e);
		if (!opts?.silent) {
			showError("Error", err.message);
		}
		throw err;
	}
}
