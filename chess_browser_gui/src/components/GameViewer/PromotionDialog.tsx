import { For } from "solid-js";
import { useDispatch } from "../../actions";
import { Button } from "../ui/Button";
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
			title={`Promote pawn on ${squareLabel}`}
			footer={
				<Button
					variant="cancel"
					onClick={() => dispatch("move.cancel-promotion")}
				>
					Cancel
				</Button>
			}
		>
			<div class="dialog__body">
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
		</Modal>
	);
}
