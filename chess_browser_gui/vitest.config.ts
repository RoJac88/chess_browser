import solid from "vite-plugin-solid";
import { defineConfig } from "vitest/config";

export default defineConfig({
	plugins: [solid()],
	test: {
		// Heuristics are pure functions; the solid plugin is only needed so
		// the solid-chessboard barrel (which pulls JSX source) transforms.
		environment: "node",
		server: {
			deps: {
				// The linked package ships TS/TSX source; vitest's native
				// type-stripping can't handle node_modules files, so it must
				// go through the vite transform pipeline instead.
				inline: ["solid-chessboard"],
			},
		},
	},
});
