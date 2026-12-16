import { For } from "solid-js";
import { useDispatch } from "../../actions";
import { Button } from "../ui/Button";
import { DialogFooter } from "../ui/DialogFooter";
import { Modal } from "../ui/Modal";
import "./PromotionDialog.css";

type PromotionRole = "queen" | "rook" | "bishop" | "knight";

const PIECE_ROLES: { role: PromotionRole; label: string }[] = [
	{ role: "queen", label: "Queen" },
	{ role: "rook", label: "Rook" },
	{ role: "bishop", label: "Bishop" },
	{ role: "knight", label: "Knight" },
];

interface PromotionDialogProps {
	color: "white" | "black";
	destSquare: string;
	onSelect: (role: PromotionRole) => void;
	onCancel: () => void;
}

export function PromotionDialog(props: PromotionDialogProps) {
	const dispatch = useDispatch();
	const squareLabel = `${props.destSquare[0].toUpperCase()}${props.destSquare[1]}`;
	return (
		<Modal
			size="sm"
			onClose={() => dispatch("move.cancel-promotion")}
			class="promotion-dialog"
			ariaLabel="Promote pawn"
		>
			<div class="dialog__body">
				<h2 class="dialog__title">Promote pawn on {squareLabel} to...</h2>
				<div class="promotion-dialog__grid">
					<For each={PIECE_ROLES}>
						{(piece) => (
							<button
								type="button"
								class="promotion-dialog__piece"
								onClick={() =>
									dispatch("move.promote-pawn", { role: piece.role })
								}
								aria-label={piece.label}
								title={piece.label}
							>
								<div class={`scg-piece ${piece.role} ${props.color}`} />
							</button>
						)}
					</For>
				</div>
			</div>
			<DialogFooter>
				<Button
					variant="cancel"
					onClick={() => dispatch("move.cancel-promotion")}
				>
					Cancel
				</Button>
			</DialogFooter>
		</Modal>
	);
}
