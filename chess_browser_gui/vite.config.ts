import { defineConfig } from "vite";
import solid from "vite-plugin-solid";

// @ts-expect-error process is a nodejs global
const host = process.env.TAURI_DEV_HOST;

// https://vite.dev/config/
export default defineConfig(async () => ({
	plugins: [
		solid({
			include: ["src/**/*.{ts,tsx}", "../solid-chessboard/src/**/*.{ts,tsx}"],
		}),
	],

	optimizeDeps: {
		// solid-chessboard ships JSX source (workspace:*); esbuild's pre-bundler
		// would compile it with React's JSX transform, crashing on mount.
		// Excluding it serves the source directly so vite-plugin-solid
		// compiles it with the Solid transform.
		exclude: ["solid-chessboard"],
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
