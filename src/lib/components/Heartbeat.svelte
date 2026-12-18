<script lang="ts">
  import { HEARTBEAT_PERIOD } from "$lib/live-amount";
  import { heartbeatAnimation } from "$lib/heartbeat";

  let { active }: { active: boolean } = $props();
</script>

<div class="heartbeat" class:active style:--beat-period={`${HEARTBEAT_PERIOD}ms`} aria-hidden="true">
  <svg viewBox="0 0 180 56" fill="none">
    <path class="line" d="M0 29h49l9-10 9 23 10-34 11 31 8-10h84" />
    <path class="trace" use:heartbeatAnimation={active} d="M0 29h49l9-10 9 23 10-34 11 31 8-10h84" />
  </svg>
  <span class="heart" use:heartbeatAnimation={active}>♥</span>
</div>

<style>
  .heartbeat { display: flex; align-items: center; gap: 7px; color: var(--pulse); }
  svg { width: 115px; height: 36px; overflow: visible; }
  path { stroke: currentColor; stroke-width: 2.5; stroke-linecap: round; stroke-linejoin: round; }
  .line { opacity: .4; }
  .trace { opacity: .65; }
  .heart { font-size: 19px; line-height: 1; opacity: .85; }
  .active .trace { animation: trace var(--beat-period) ease-in-out infinite; }
  .active .heart { animation: beat var(--beat-period) ease-in-out infinite; }
  @keyframes trace {
    0%, 38%, 66%, 100% { opacity: .4; }
    46%, 54% { opacity: 1; }
  }
  @keyframes beat {
    0%, 40%, 60%, 100% { transform: scale(1); }
    46% { transform: scale(1.45); }
    50% { transform: scale(1); }
    54% { transform: scale(1.25); }
  }
  @media (prefers-reduced-motion: reduce) {
    .active .trace, .active .heart { animation: none; }
  }
</style>
