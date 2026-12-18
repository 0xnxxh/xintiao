<script lang="ts">
  // 工作制：双休 / 大小周 / 单休 / 自定义每周工作日。
  import type { WeekPattern } from "$lib/types";

  let { pattern = $bindable(), today }: { pattern: WeekPattern; today: string } = $props();

  type Mode = "doubleRest" | "bigSmallWeek" | "singleRest" | "custom";
  const weekdayNames = ["周一", "周二", "周三", "周四", "周五", "周六", "周日"];
  const mode = $derived(Object.keys(pattern)[0] as Mode);
  const customDays = $derived("custom" in pattern ? pattern.custom.workWeekdays : null);

  const dayNumber = (date: string) => Math.round(Date.parse(`${date}T00:00:00Z`) / 86_400_000);
  const addDays = (date: string, days: number) =>
    new Date(Date.parse(`${date}T00:00:00Z`) + days * 86_400_000).toISOString().slice(0, 10);
  /** 所在周的周一（1970-01-01 是周四） */
  const monday = (date: string) => dayNumber(date) - ((((dayNumber(date) + 3) % 7) + 7) % 7);

  /** 今天所在的周是不是大周；大小周以外的工作制为 null。 */
  const isBigWeek = $derived(
    "bigSmallWeek" in pattern
      ? ((monday(today) - monday(pattern.bigSmallWeek.bigWeekContaining)) / 7) % 2 === 0
      : null,
  );

  const bigSmallWeek = (big: boolean): WeekPattern => ({
    bigSmallWeek: { bigWeekContaining: big ? today : addDays(today, 7) },
  });

  function setMode(next: Mode) {
    if (next === mode) return;
    if (next === "doubleRest") pattern = { doubleRest: {} };
    else if (next === "singleRest") pattern = { singleRest: {} };
    else if (next === "bigSmallWeek") pattern = bigSmallWeek(true);
    else pattern = { custom: { workWeekdays: [1, 2, 3, 4, 5] } };
  }

  function toggleDay(day: number, on: boolean) {
    const days = new Set(customDays ?? []);
    if (on) days.add(day);
    else days.delete(day);
    pattern = { custom: { workWeekdays: [...days].sort((a, b) => a - b) } };
  }
</script>

<label class="field">
  工作制
  <select value={mode} onchange={(e) => setMode(e.currentTarget.value as Mode)}>
    <option value="doubleRest">双休</option>
    <option value="bigSmallWeek">大小周</option>
    <option value="singleRest">单休</option>
    <option value="custom">自定义</option>
  </select>
</label>
{#if isBigWeek !== null}
  <label class="field">
    本周
    <select
      value={isBigWeek ? "big" : "small"}
      onchange={(e) => (pattern = bigSmallWeek(e.currentTarget.value === "big"))}
    >
      <option value="big">大周（周六上班）</option>
      <option value="small">小周（双休）</option>
    </select>
  </label>
  <p class="caption secondary">之后每周自动交替。</p>
{/if}
{#if customDays}
  <div class="weekdays" role="group" aria-label="每周工作日">
    {#each weekdayNames as name, index (name)}
      <label class:on={customDays.includes(index + 1)}>
        <input
          type="checkbox"
          checked={customDays.includes(index + 1)}
          onchange={(e) => toggleDay(index + 1, e.currentTarget.checked)}
        />
        {name}
      </label>
    {/each}
  </div>
  {#if customDays.length === 0}
    <p class="caption warning">没有选择任何工作日，金额不会跳动。</p>
  {/if}
{/if}

<style>
  .weekdays {
    display: flex;
    gap: 4px;
  }

  .weekdays label {
    flex: 1;
    text-align: center;
    padding: 5px 0;
    border-radius: 7px;
    border: 1px solid var(--border);
    color: var(--text-secondary);
    font-size: 11.5px;
  }

  .weekdays label.on {
    background: var(--brand);
    border-color: var(--brand);
    color: var(--card-bg);
  }

  .weekdays input {
    position: absolute;
    opacity: 0;
    pointer-events: none;
  }
</style>
