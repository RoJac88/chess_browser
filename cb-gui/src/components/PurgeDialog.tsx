import { ConfirmDialog } from './ui/ConfirmDialog';

interface PurgeDialogProps {
  dbName: string;
  state: 'confirm' | 'purging';
  error: string | null;
  onConfirm: () => void;
  onClose: () => void;
}

export function PurgeDialog(props: PurgeDialogProps) {
  return (
    <ConfirmDialog
      title="Remove deleted games"
      message={
        <>
          Permanently remove all soft-deleted games from{' '}
          <strong>{props.dbName}</strong>? This cannot be undone. Their game records and
          indexes are freed.
        </>
      }
      confirmLabel="Remove"
      busy={props.state === 'purging'}
      busyTitle="Removing deleted games..."
      busyMessage={
        <>
          Removing soft-deleted games from <strong>{props.dbName}</strong>...
        </>
      }
      danger
      error={props.error}
      onConfirm={props.onConfirm}
      onClose={props.onClose}
    />
  );
}
