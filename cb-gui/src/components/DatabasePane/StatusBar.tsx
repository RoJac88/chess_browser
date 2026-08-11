import { Show } from 'solid-js';
import { FilterIcon } from '../icons';
import './StatusBar.css';

interface StatusBarProps {
  totalCount: number;
  filteredCount: number;
  selectedCount: number;
  filterActive: boolean;
  loading?: boolean;
  filterLoading?: boolean;
}

export function StatusBar(props: StatusBarProps) {
  return (
    <div class="status-bar">
      <Show when={!props.loading && !props.filterLoading} fallback={
        <span>{props.filterLoading ? 'Filtering...' : 'Loading...'}</span>
      }>
        <Show when={props.filterActive} fallback={
          <span>{props.totalCount.toLocaleString()} games</span>
        }>
          <span class="status-bar__filtered">
            <FilterIcon size={12} /> {props.filteredCount.toLocaleString()} of {props.totalCount.toLocaleString()} games
          </span>
        </Show>
      </Show>
      <Show when={props.selectedCount > 0}>
        <span class="status-bar__selected">
          · {props.selectedCount.toLocaleString()} selected
        </span>
      </Show>
    </div>
  );
}
