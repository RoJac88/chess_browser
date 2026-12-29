import { describe, expect, it } from "vitest";
import { formatBytes, formatDownloadProgress } from "./format";

describe("formatBytes", () => {
	it("rounds fractional byte counts such as per-game averages", () => {
		expect(formatBytes(188.71090733590734)).toBe("189 B");
		expect(formatBytes(0.4)).toBe("0 B");
	});

	it("moves to kilobytes once the rounded value reaches 1024", () => {
		expect(formatBytes(1023.6)).toBe("1.0 KB");
	});

	it("keeps the existing unit formatting", () => {
		expect(formatBytes(512)).toBe("512 B");
		expect(formatBytes(1536)).toBe("1.5 KB");
		expect(formatBytes(5.3 * 1024 * 1024)).toBe("5.3 MB");
		expect(formatBytes(300 * 1024 * 1024)).toBe("300 MB");
	});
});

describe("formatDownloadProgress", () => {
	it("shows the total only when the server announced one", () => {
		const mb = 1024 * 1024;
		expect(formatDownloadProgress(12.3 * mb, 109 * mb)).toBe(
			"12.3 MB of 109 MB",
		);
		expect(formatDownloadProgress(12.3 * mb, null)).toBe("12.3 MB");
	});
});
