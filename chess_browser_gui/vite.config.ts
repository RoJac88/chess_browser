import { defineConfig } from "vite";
import solid from "vite-plugin-solid";

// @ts-expect-error process is a nodejs global
const host = process.env.TAURI_DEV_HOST;

// https://vite.dev/config/
export default defineConfig(async () => ({
	plugins: [
		solid({
			include: [
				"src/**/*.{ts,tsx}",
				"../solid-chessboard/src/**/*.{ts,tsx}",
				// Deps below ship raw JSX under their `solid` export
				// condition (solid-icons fa/*.js imports ../lib/index.jsx;
				// @kobalte/core dist chunks are .jsx). They need the Solid
				// transform too, otherwise Vite/esbuild falls back to the
				// React JSX transform and the app crashes on mount with
				// `React is not defined`.
				// RegExps (not globs) so they also match Windows backslash
				// paths. Any new Solid dep shipping raw JSX needs adding here.
				/solid-icons/,
				/@kobalte/,
			],
		}),
	],

	optimizeDeps: {
		// Same deps ship JSX source; esbuild's pre-bundler would compile it
		// with React's JSX transform, crashing on mount (React is not
		// defined). Excluding them serves the source directly so
		// vite-plugin-solid compiles it with the Solid transform.
		exclude: ["solid-chessboard", "solid-icons", "@kobalte/core"],
	},

	resolve: {
		dedupe: ["solid-js"],
		conditions: ["solid"],
	},

	// Vite options tailored for Tauri development and only applied in `tauri dev` or `tauri build`
	//
	// 1. prevent Vite from obscuring rust errors
	clearScreen: false,
	// 2. tauri expects a fixed port, fail if that port is not available
	server: {
		port: 1420,
		strictPort: true,
		host: host || false,
		hmr: host
			? {
					protocol: "ws",
					host,
					port: 1421,
				}
			: undefined,
		fs: {
			allow: [".."],
		},
		watch: {
			// 3. tell Vite to ignore watching `src-tauri`
			ignored: ["**/src-tauri/**"],
		},
	},
}));
