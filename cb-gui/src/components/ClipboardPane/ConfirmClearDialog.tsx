import { ConfirmDialog } from '../ui/ConfirmDialog';

interface ConfirmClearDialogProps {
  deleting: boolean;
  onConfirm: () => void;
  onClose: () => void;
}

export function ConfirmClearDialog(props: ConfirmClearDialogProps) {
  return (
    <ConfirmDialog
      title="Clear app scratch"
      message="This will permanently remove all games from the app scratch. This cannot be undone."
      confirmLabel="Clear"
      busy={props.deleting}
      busyTitle="Clearing..."
      busyMessage="Emptying the app scratch..."
      danger
      onConfirm={props.onConfirm}
      onClose={props.onClose}
    />
  );
}
