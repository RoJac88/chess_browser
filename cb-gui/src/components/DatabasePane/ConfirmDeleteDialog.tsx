import { ConfirmDialog } from '../ui/ConfirmDialog';

interface ConfirmDeleteDialogProps {
  count: number;
  dbName: string;
  deleting: boolean;
  onConfirm: () => void;
  onClose: () => void;
}

export function ConfirmDeleteDialog(props: ConfirmDeleteDialogProps) {
  return (
    <ConfirmDialog
      title="Delete games"
      message={
        <>
          Delete <strong>{props.count}</strong> game{props.count !== 1 ? 's' : ''} from{' '}
          <strong>{props.dbName}</strong>? This permanently removes them from the PGN file and
          cannot be undone.
        </>
      }
      confirmLabel="Delete"
      busy={props.deleting}
      busyTitle="Deleting..."
      busyMessage={
        <>
          Removing <strong>{props.count}</strong> game{props.count !== 1 ? 's' : ''} from{' '}
          <strong>{props.dbName}</strong>...
        </>
      }
      danger
      onConfirm={props.onConfirm}
      onClose={props.onClose}
    />
  );
}
