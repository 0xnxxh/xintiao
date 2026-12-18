<script lang="ts">
  import { onMount, untrack } from "svelte";
  import { HIDDEN } from "$lib/format";
  import { HEARTBEAT_PERIOD, amountAt, nextHeartbeatDelay } from "$lib/live-amount";
  import { heartbeatAnimation } from "$lib/heartbeat";
  import type { Appearance, TickView } from "$lib/types";
  import FlipDigit from "./FlipDigit.svelte";

  let { tick, blurred, mode, font }: { tick: TickView; blurred: boolean; mode: Appearance["amountMotion"]; font: Appearance["amountFont"] } = $props();
  let text = $state<string | null>(null);
  let reduced = $state(false);
  let visible = $state(true);
  const earning = $derived(tick.earning && !blurred && !!tick.dashboard?.snapshot.amountAvailable);
  const whole = $derived(text?.split(".")[0] ?? "");
  const fraction = $derived(text?.split(".")[1] ?? "");

  onMount(() => {
    const preference = matchMedia("(prefers-reduced-motion: reduce)");
    const syncPreference = () => (reduced = preference.matches);
    const syncVisibility = () => (visible = !document.hidden);
    syncPreference();
    syncVisibility();
    preference.addEventListener("change", syncPreference);
    document.addEventListener("visibilitychange", syncVisibility);
    return () => {
      preference.removeEventListener("change", syncPreference);
      document.removeEventListener("visibilitychange", syncVisibility);
    };
  });

  $effect(() => {
    if (!earning || reduced) text = amountAt(tick, Date.now());
  });

  $effect(() => {
    const running = earning && !reduced && visible;
    const selectedMode = mode;
    if (!running) return;
    let timer: ReturnType<typeof setTimeout>;
    function update() {
      const now = Date.now();
      text = amountAt(untrack(() => tick), now);
      const currentTime = document.timeline.currentTime;
      const timelineTime = typeof currentTime === "number" ? currentTime : performance.now();
      const wait = selectedMode === "heartbeat" ? nextHeartbeatDelay(timelineTime) : selectedMode === "splitFlap" ? 800 : 50;
      timer = setTimeout(update, wait);
    }
    update();
    return () => clearTimeout(timer);
  });
</script>

<span class="amount digits" class:tall={font === "tall"} class:serif={font === "serif"} class:monospace={font === "monospace"} class:beating={earning && mode === "heartbeat"} style:--beat-period={`${HEARTBEAT_PERIOD}ms`}
  use:heartbeatAnimation={earning && mode === "heartbeat"}
  aria-label={`¥ ${!tick.dashboard?.snapshot.amountAvailable ? "不可计算" : blurred || text === null ? HIDDEN : text}`}>
  <span class="unit" aria-hidden="true">¥</span>
  {#if !tick.dashboard?.snapshot.amountAvailable}
    <span class="whole" aria-hidden="true">—</span>
  {:else if blurred || text === null}
    <span class="whole" aria-hidden="true">{HIDDEN}</span>
  {:else if mode === "splitFlap"}
    <span class="whole flap-amount" aria-hidden="true">
      {#each whole.split("") as digit, index (whole.length - index)}
        {#if /\d/.test(digit)}<FlipDigit {digit} animated={earning && !reduced && visible} />{:else}{digit}{/if}
      {/each}
    </span><span class="fraction flap-amount" aria-hidden="true">.
      {#each fraction.split("") as digit, index (index)}<FlipDigit {digit} animated={earning && !reduced && visible} />{/each}
    </span>
  {:else}
    <span class="whole" aria-hidden="true">{whole}</span><span class="fraction" aria-hidden="true">.{fraction}</span>
  {/if}
</span>

<style>
  .amount { display: inline-flex; align-items: baseline; gap: 2px; color: var(--text); font-weight: 700; }
  .unit { font-size: 19px; font-weight: 500; }
  .whole { font-size: 42px; line-height: 1.1; }
  .fraction { font-size: 25px; opacity: .7; }
  .amount.serif { font-family: serif; }
  .amount.monospace { font-family: monospace; }
  .amount.tall { padding: 5px 0; }
  .tall .whole, .tall .fraction { display: inline-block; transform: scaleY(1.2); }
  .flap-amount { white-space: nowrap; }
  .amount.beating {
    animation: pulse var(--beat-period) ease-in-out infinite;
    transform-origin: left center;
  }
  @keyframes pulse {
    0%, 40%, 60%, 100% { transform: scale(1); }
    46% { transform: scale(1.14); }
    50% { transform: scale(1); }
    54% { transform: scale(1.08); }
  }
  @media (prefers-reduced-motion: reduce) {
    .amount.beating { animation: none; }
  }
</style>
