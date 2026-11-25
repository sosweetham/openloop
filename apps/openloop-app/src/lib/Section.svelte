<script lang="ts">
  import type { Snippet } from "svelte";

  // A page of the window: its title, its few acts at the trailing end, and what it holds.
  let {
    id,
    title,
    subtitle,
    actions,
    children,
  }: { id: string; title: string; subtitle?: string; actions?: Snippet; children: Snippet } = $props();
</script>

<section aria-labelledby="{id}-title">
  <header>
    <div>
      <h1 id="{id}-title" tabindex="-1">{title}</h1>
      {#if subtitle}<p class="secondary">{subtitle}</p>{/if}
    </div>
    {#if actions}<div class="actions">{@render actions()}</div>{/if}
  </header>
  {@render children()}
</section>

<style>
  header {
    display: flex;
    align-items: flex-end;
    justify-content: space-between;
    gap: 12px;
    min-height: 30px;
    margin: 0 2px 14px;
  }

  h1 {
    font-size: 20px;
    font-weight: 600;
    letter-spacing: -0.015em;
    outline: none;
  }

  header p {
    margin-top: 2px;
  }

  .actions {
    display: flex;
    gap: 6px;
  }
</style>
