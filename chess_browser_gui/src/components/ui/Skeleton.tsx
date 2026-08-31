import type { JSX } from "solid-js";
import { splitProps } from "solid-js";
import "./Skeleton.css";

interface SkeletonProps extends JSX.HTMLAttributes<HTMLDivElement> {}

/**
 * Shimmering placeholder block for content that has not loaded yet.
 * Purely presentational: hidden from assistive technology.
 */
export function Skeleton(props: SkeletonProps) {
	const [local, others] = splitProps(props, ["class"]);
	return (
		<div
			class={`skeleton ${local.class ?? ""}`}
			aria-hidden="true"
			{...others}
		/>
	);
}

interface SkeletonTextProps {
	/** Number of placeholder lines; the last one is shortened. */
	lines?: number;
	class?: string;
}

/** A stack of text-line placeholders. */
export function SkeletonText(props: SkeletonTextProps) {
	const lines = () => Array.from({ length: Math.max(props.lines ?? 3, 1) });
	return (
		<div class={`skeleton-text ${props.class ?? ""}`} aria-hidden="true">
			{lines().map((_, index) => (
				<Skeleton
					class={`skeleton-text__line ${
						index === lines().length - 1 ? "skeleton-text__line--short" : ""
					}`}
				/>
			))}
		</div>
	);
}
