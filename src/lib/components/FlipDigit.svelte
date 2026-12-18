<script lang="ts">
  import { untrack } from "svelte";

  let { digit, animated }: { digit: string; animated: boolean } = $props();
  let current = $state(untrack(() => digit));
  let previous = $state(untrack(() => digit));
  let flipping = $state(false);

  $effect.pre(() => {
    if (!animated) {
      current = digit;
      previous = digit;
      flipping = false;
    } else if (digit !== current) {
      previous = current;
      current = digit;
      flipping = true;
    }
  });

  $effect(() => {
    if (!flipping) return;
    current;
    const timer = setTimeout(() => (flipping = false), 700);
    return () => clearTimeout(timer);
  });
</script>

<span class="digit">
  <span class:hidden={animated && flipping && previous !== current}>{current}</span>
  {#if animated && flipping && previous !== current}
    {#key current}
      <span class="half upper next-upper"><span>{current}</span></span>
      <span class="half lower previous-lower"><span>{previous}</span></span>
      <span class="half upper fold"><span>{previous}</span></span>
      <span class="half lower unfold" onanimationend={() => (flipping = false)}><span>{current}</span></span>
    {/key}
  {/if}
</span>

<style>
  .digit { position: relative; display: inline-block; min-width: .66em; margin: 0 .025em; text-align: center; perspective: 8em; }
  .hidden { visibility: hidden; }
  .half { position: absolute; left: 0; width: 100%; height: 50%; overflow: hidden; backface-visibility: hidden; }
  .half span { position: absolute; left: 0; width: 100%; }
  .upper { top: 0; transform-origin: bottom; }
  .upper span { top: 0; }
  .lower { bottom: 0; transform-origin: top; }
  .lower span { bottom: 0; }
  .next-upper { visibility: hidden; animation: show 0s linear .32s forwards; }
  .previous-lower { animation: hide 0s linear .32s forwards; }
  .fold { animation: fold .32s ease-in both; }
  .unfold { animation: unfold .32s ease-out .32s both; }
  @keyframes show { to { visibility: visible; } }
  @keyframes hide { to { visibility: hidden; } }
  @keyframes fold { to { transform: rotateX(-90deg); } }
  @keyframes unfold { from { transform: rotateX(90deg); } to { transform: rotateX(0); } }
  @media (prefers-reduced-motion: reduce) {
    .hidden { visibility: visible; }
    .half { display: none; }
  }
</style>
