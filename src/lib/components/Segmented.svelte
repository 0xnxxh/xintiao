<script lang="ts" generics="T extends string">
  import { nextRadioIndex } from "$lib/radio-nav";

  let {
    value,
    options,
    label,
    onchange,
  }: { value: T; options: [T, string][]; label: string; onchange: (value: T) => void } = $props();
  let group: HTMLDivElement;
  const checked = $derived(options.findIndex(([option]) => option === value));

  function keydown(event: KeyboardEvent, index: number) {
    const next = nextRadioIndex(event.key, index, options.length);
    if (next === null) return;
    event.preventDefault();
    (group.children[next] as HTMLButtonElement).focus();
    if (next !== index) onchange(options[next][0]);
  }
</script>

<div class="segmented" role="radiogroup" aria-label={label} bind:this={group}>
  {#each options as [option, text], index (option)}
    <button
      type="button"
      role="radio"
      aria-checked={value === option}
      tabindex={index === Math.max(checked, 0) ? 0 : -1}
      class:selected={value === option}
      onclick={() => onchange(option)}
      onkeydown={(event) => keydown(event, index)}
    >
      {text}
    </button>
  {/each}
</div>

<style>
  .segmented {
    display: flex;
    gap: 4px;
    padding: 3px;
    border-radius: 9px;
    background: var(--brand-soft);
  }

  button {
    flex: 1;
    border: none;
    background: none;
    padding: 6px 0;
    font-size: 11.5px;
    font-weight: 500;
    color: var(--text-secondary);
  }

  button.selected {
    background: var(--card-bg);
    color: var(--brand);
  }
</style>
