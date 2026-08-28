import { createSignal, For, Show } from "solid-js";
import { useAction, useDispatch } from "../../actions";
import { CheckboxRow } from "../ui/CheckboxRow";
import { ConfirmDialog } from "../ui/ConfirmDialog";
import "./ClearAnnotationsDialog.css";

interface CommentSelections {
	prose: boolean;
	clocks: boolean;
	drawings: boolean;
	eval: boolean;
	unknownTags: boolean;
	initialComments: boolean;
}

interface ClearAnnotationsDialogProps {
	onConfirm: (selections: {
		nags: boolean;
		variations: boolean;
		comments: CommentSelections;
	}) => void;
	onCancel: () => void;
}

const COMMENT_OPTIONS: { key: keyof CommentSelections; label: string }[] = [
	{ key: "prose", label: "Prose" },
	{ key: "clocks", label: "Clocks" },
	{ key: "drawings", label: "Drawings" },
	{ key: "eval", label: "Eval" },
	{ key: "unknownTags", label: "Unknown comment tags" },
	{ key: "initialComments", label: "Initial comments" },
];

export function ClearAnnotationsDialog(props: ClearAnnotationsDialogProps) {
	const dispatch = useDispatch();
	const [nags, setNags] = createSignal(false);
	const [variations, setVariations] = createSignal(false);
	const [comments, setComments] = createSignal<CommentSelections>({
		prose: false,
		clocks: false,
		drawings: false,
		eval: false,
		unknownTags: false,
		initialComments: false,
	});

	const allCommentsChecked = () =>
		COMMENT_OPTIONS.every((option) => comments()[option.key]);
	const noCommentsChecked = () =>
		COMMENT_OPTIONS.every((option) => !comments()[option.key]);

	const setAllComments = (checked: boolean) => {
		setComments((current) => {
			const next = { ...current };
			for (const option of COMMENT_OPTIONS) next[option.key] = checked;
			return next;
		});
	};

	const setComment = (key: keyof CommentSelections, checked: boolean) => {
		setComments((current) => ({ ...current, [key]: checked }));
	};

	const collectAndConfirm = () => {
		props.onConfirm({
			nags: nags(),
			variations: variations(),
			comments: comments(),
		});
	};

	useAction({ id: "annotations.clear.confirm", run: collectAndConfirm });
	useAction({ id: "dialog.confirm", run: collectAndConfirm });
	useAction({ id: "dialog.cancel", run: props.onCancel });

	return (
		<ConfirmDialog
			title="Clear annotations"
			message="Select what to remove from the game."
			confirmLabel="Clear"
			danger
			registerActions={false}
			onConfirm={() => dispatch("dialog.confirm")}
			onCancel={() => dispatch("dialog.cancel")}
		>
			<div class="clear-annotations-dialog__list">
				<CheckboxRow
					checked={nags()}
					onChange={setNags}
					label="NAGs (!, ?, !!, etc.)"
				/>
				<CheckboxRow
					checked={variations()}
					onChange={setVariations}
					label="Variations (keep main line only)"
				/>
				<CheckboxRow
					checked={allCommentsChecked()}
					indeterminate={!allCommentsChecked() && !noCommentsChecked()}
					onChange={setAllComments}
					label="Comments"
				/>
				<div class="clear-annotations-dialog__nested">
					<For each={COMMENT_OPTIONS}>
						{(option) => (
							<CheckboxRow
								checked={comments()[option.key]}
								onChange={(checked) => setComment(option.key, checked)}
								label={option.label}
							/>
						)}
					</For>
				</div>
			</div>
		</ConfirmDialog>
	);
}
