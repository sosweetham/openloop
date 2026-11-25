<script lang="ts">
  let { onrestart }: { onrestart: () => void } = $props();
</script>

<div class="banner" role="status">
  <p>Some saved settings take effect when openloopd restarts.</p>
  <button class="primary" onclick={onrestart}>Restart openloopd to apply</button>
</div>

<style>
  .banner {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 8px 12px;
    margin-bottom: 16px;
    padding: 9px 12px;
    border-radius: var(--radius);
    background: var(--tint-orange);
    box-shadow: 0 0 0 1px color-mix(in oklab, var(--orange) 22%, transparent);
  }

  .banner p {
    flex: 1 1 180px;
  }
</style>
