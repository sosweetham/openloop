<script lang="ts">
  let {
    label,
    hint,
    checked,
    disabled = false,
    onchange,
  }: {
    label: string;
    hint?: string;
    checked: boolean;
    disabled?: boolean;
    onchange: (checked: boolean) => void;
  } = $props();
  const id = $props.id();
</script>

<div class="row" class:disabled>
  <label for={id}>
    {label}
    {#if hint}<span class="hint" id="{id}-hint">{hint}</span>{/if}
  </label>
  <input
    {id}
    type="checkbox"
    role="switch"
    {checked}
    {disabled}
    aria-describedby={hint ? `${id}-hint` : undefined}
    onchange={(e) => onchange(e.currentTarget.checked)}
  />
</div>

<style>
  .disabled label {
    opacity: 0.5;
  }

  input {
    appearance: none;
    -webkit-appearance: none;
    flex: none;
    width: 32px;
    height: 19px;
    margin: 0;
    border-radius: 999px;
    background: var(--control);
    box-shadow: inset 0 0 0 0.5px var(--separator);
    position: relative;
    transition: background 0.15s;
  }

  input::after {
    content: "";
    position: absolute;
    top: 2px;
    left: 2px;
    width: 15px;
    height: 15px;
    border-radius: 50%;
    background: #fff;
    box-shadow: 0 1px 2px rgb(0 0 0 / 0.3);
    transition: transform 0.15s;
  }

  input:checked {
    background: var(--accent);
  }

  input:checked::after {
    transform: translateX(13px);
  }

  input:disabled {
    opacity: 0.5;
  }
</style>
