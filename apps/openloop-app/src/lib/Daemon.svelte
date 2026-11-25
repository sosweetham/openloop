<script lang="ts">
  import { duration } from "./format";
  import type { CallError, Status } from "./types";

  let {
    status,
    error,
    restarting,
    now,
  }: {
    status: Status | null;
    error: CallError | null;
    restarting: boolean;
    now: number;
  } = $props();
</script>

<section class="daemon" aria-live="polite" aria-label="openloopd">
  {#if restarting}
    <div class="state">
      <span class="dot orange" aria-hidden="true"></span>
      <div>
        <h2>openloopd is restarting</h2>
        <p class="secondary">The headset reconnects in a moment.</p>
      </div>
    </div>
  {:else if status}
    <div class="state">
      <span class="dot green" aria-hidden="true"></span>
      <div>
        <h2>openloopd is running</h2>
        <p class="secondary selectable">
          {status.version} · pid {status.pid} · up {duration(now - status.started_ms)}
        </p>
      </div>
    </div>
  {:else if error?.kind === "not_running"}
    <div class="state">
      <span class="dot red" aria-hidden="true"></span>
      <div>
        <h2>openloopd is not running</h2>
        <p class="secondary">
          It owns the headset, so nothing streams without it. From your OpenLoop checkout, install
          and start it with:
        </p>
        <pre class="command">scripts/openloopd.sh install</pre>
        <p class="secondary small selectable">No control socket at {error.socket}</p>
      </div>
    </div>
  {:else if error}
    <div class="state">
      <span class="dot orange" aria-hidden="true"></span>
      <div>
        <h2>openloopd does not answer</h2>
        <p class="secondary selectable">
          {error.kind === "failed" ? error.message : "It took too long to reply."}
        </p>
      </div>
    </div>
  {:else}
    <div class="state">
      <span class="dot" aria-hidden="true"></span>
      <h2>Looking for openloopd…</h2>
    </div>
  {/if}
</section>

<style>
  .daemon {
    padding: 14px;
    background: var(--group);
    border-radius: var(--radius);
    box-shadow:
      0 0 0 1px var(--separator),
      var(--shadow);
  }

  .state {
    display: flex;
    gap: 10px;
    align-items: flex-start;
  }

  h2 {
    font-size: 15px;
    font-weight: 600;
  }

  .state p {
    margin-top: 2px;
  }

  .dot {
    flex: none;
    width: 10px;
    height: 10px;
    margin-top: 5px;
    border-radius: 50%;
    background: var(--secondary);
  }

  .dot.green {
    background: var(--green);
  }

  .dot.orange {
    background: var(--orange);
  }

  .dot.red {
    background: var(--red);
  }

  .command {
    margin: 8px 0;
    padding: 6px 9px;
    border-radius: 6px;
    background: var(--control);
  }
</style>
