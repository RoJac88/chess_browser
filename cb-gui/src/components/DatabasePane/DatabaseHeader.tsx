import './DatabaseHeader.css';

interface DatabaseHeaderProps {
  name: string;
}

export function DatabaseHeader(props: DatabaseHeaderProps) {
  return (
    <div class="database-header">
      <span class="database-header__name">{props.name}</span>
    </div>
  );
}
