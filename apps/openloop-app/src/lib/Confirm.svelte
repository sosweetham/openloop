<script lang="ts">
  let {
    title,
    message,
    confirmLabel,
    open = $bindable(false),
    destructive = false,
    onconfirm,
  }: {
    title: string;
    message: string;
    confirmLabel: string;
    open: boolean;
    /** The act cannot be undone: its button is red. */
    destructive?: boolean;
    onconfirm: () => void;
  } = $props();
  let dialog: HTMLDialogElement;
  const id = $props.id();

  $effect(() => {
    if (open && !dialog.open) dialog.showModal();
    if (!open && dialog.open) dialog.close();
  });
</script>

<dialog
  bind:this={dialog}
  aria-labelledby="{id}-title"
  aria-describedby="{id}-message"
  onclose={() => (open = false)}
>
  <h3 id="{id}-title">{title}</h3>
  <p id="{id}-message">{message}</p>
  <div class="buttons">
    <button onclick={() => (open = false)}>Cancel</button>
    <button
      class="primary"
      class:destructive
      onclick={() => {
        open = false;
        onconfirm();
      }}>{confirmLabel}</button
    >
  </div>
</dialog>

<style>
  dialog {
    width: min(340px, calc(100vw - 32px));
    border: 0;
    border-radius: 12px;
    padding: 18px;
    background: var(--group);
    color: var(--text);
    box-shadow:
      0 0 0 0.5px var(--separator),
      0 16px 40px rgb(0 0 0 / 0.3);
  }

  dialog::backdrop {
    background: rgb(0 0 0 / 0.2);
  }

  h3 {
    font-size: 13px;
    font-weight: 600;
    margin-bottom: 6px;
  }

  p {
    color: var(--secondary);
  }

  .destructive {
    background: var(--red);
    color: var(--on-accent);
  }

  .buttons {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    margin-top: 16px;
  }
</style>
