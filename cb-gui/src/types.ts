export type FsEntryType = 'directory' | 'pgn_file' | 'database';

export interface FsEntry {
  name: string;
  path: string;
  entry_type: FsEntryType;
}

export interface GameRecord {
  id: number;
  white: string;
  black: string;
  white_elo: number | null;
  black_elo: number | null;
  event: string;
  site: string;
  date: string;
  date_year: number | null;
  date_month: number | null;
  date_day: number | null;
  round: string;
  result: '1-0' | '0-1' | '1/2-1/2' | '*';
  moves: number;
}

export interface ColumnDef {
  key: keyof GameRecord;
  label: string;
  width: number;
  sortable: boolean;
  visible: boolean;
}

export interface SortState {
  column: keyof GameRecord;
  direction: 'asc' | 'desc';
}

export interface GameFilter {
  white?: string;
  black?: string;
  player?: string;
  minElo?: number;
  maxElo?: number;
  event?: string;
  result?: string;
  yearFrom?: number;
  yearTo?: number;
}

export interface OpenDatabase {
  path: string;
  name: string;
}

export const DEFAULT_COLUMNS: ColumnDef[] = [
  { key: 'id',        label: '#',       width: 56,  sortable: true,  visible: true  },
  { key: 'white',     label: 'White',   width: 140, sortable: true,  visible: true  },
  { key: 'black',     label: 'Black',   width: 140, sortable: true,  visible: true  },
  { key: 'white_elo', label: 'W Elo',   width: 64,  sortable: true,  visible: true  },
  { key: 'black_elo', label: 'B Elo',   width: 64,  sortable: true,  visible: true  },
  { key: 'event',     label: 'Event',   width: 180, sortable: true,  visible: true  },
  { key: 'date',      label: 'Date',    width: 96,  sortable: true,  visible: true  },
  { key: 'result',    label: 'Result',  width: 72,  sortable: true,  visible: true  },
  { key: 'moves',     label: 'Moves',   width: 64,  sortable: true,  visible: true  },
  { key: 'site',      label: 'Site',    width: 140, sortable: true,  visible: false },
  { key: 'round',     label: 'Round',   width: 64,  sortable: true,  visible: false },
];
