interface MinMaxFieldProps {
  min: string;
  max: string;
  onMinChange: (value: string) => void;
  onMaxChange: (value: string) => void;
  minPlaceholder?: string;
  maxPlaceholder?: string;
  class?: string;
}

export function MinMaxField(props: MinMaxFieldProps) {
  return (
    <div class={`form-range ${props.class ?? ''}`.trim()}>
      <input
        type="text"
        inputmode="numeric"
        class="text-input text-input--numeric"
        value={props.min}
        placeholder={props.minPlaceholder}
        onInput={(e) => props.onMinChange(e.currentTarget.value)}
      />
      <span class="form-range__separator">-</span>
      <input
        type="text"
        inputmode="numeric"
        class="text-input text-input--numeric"
        value={props.max}
        placeholder={props.maxPlaceholder}
        onInput={(e) => props.onMaxChange(e.currentTarget.value)}
      />
    </div>
  );
}
