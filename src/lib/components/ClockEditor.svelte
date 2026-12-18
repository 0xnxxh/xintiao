<script lang="ts">
  import FormActions from "$lib/components/FormActions.svelte";
  import { untrack } from "svelte";
  import { app } from "$lib/app.svelte";
  import type { ClockEntry, UserProfile } from "$lib/types";

  let { profile, date, entry, recovery, onclose }: {
    profile: UserProfile;
    date: string;
    entry: ClockEntry | null;
    recovery?: { suggestedEnd: number | null };
    onclose: (saved: boolean) => void;
  } = $props();

  const pad = (value: number) => String(value).padStart(2, "0");
  function localParts(seconds: number) {
    const value = new Date((seconds + 978307200) * 1000);
    return {
      date: `${value.getFullYear()}-${pad(value.getMonth() + 1)}-${pad(value.getDate())}`,
      time: `${pad(value.getHours())}:${pad(value.getMinutes())}:${pad(value.getSeconds())}`,
    };
  }
  function scheduleTime(seconds: number) {
    return `${pad(Math.floor(seconds / 3600))}:${pad(Math.floor(seconds % 3600 / 60))}`;
  }
  function nextDate(value: string) {
    const next = new Date(`${value}T00:00:00Z`);
    next.setUTCDate(next.getUTCDate() + 1);
    return next.toISOString().slice(0, 10);
  }

  const originalStart = untrack(() => entry ? localParts(entry.startedAt) : null);
  const originalEnd = untrack(() => {
    const end = recovery ? recovery.suggestedEnd : entry?.endedAt;
    return end == null ? null : localParts(end);
  });
  let startTime = $state(untrack(() => originalStart?.time ?? scheduleTime(profile.schedule.start)));
  let endDate = $state(untrack(() => originalEnd?.date ?? (profile.schedule.end <= profile.schedule.start ? nextDate(date) : date)));
  let endTime = $state(untrack(() => originalEnd?.time ?? (recovery ? "" : scheduleTime(profile.schedule.end))));
  let hasEnd = $state(untrack(() => !!recovery || !entry || entry.endedAt !== undefined));
  let saving = $state(false);
  let confirmingLong = $state(false);

  async function save(confirmLong = false) {
    if (saving || !startTime || (hasEnd && (!endDate || !endTime))) return;
    saving = true;
    app.error = null;
    const saved = await app.clockRecord({
      type: "save",
      date,
      startTime,
      endDate: hasEnd ? endDate : undefined,
      endTime: hasEnd ? endTime : undefined,
      expected: entry ?? undefined,
      confirmLong,
    });
    saving = false;
    if (saved) {
      onclose(true);
    } else if (!confirmLong && (app.error as string | null)?.includes("打卡间隔超过 24 小时")) {
      confirmingLong = true;
    }
  }
</script>

<section class="card clock-editor" aria-label={recovery ? "补记下班" : entry ? "编辑打卡" : "补录打卡"} oninput={() => (confirmingLong = false)}>
  <h2>{recovery ? "补记下班" : entry ? "编辑打卡" : "补录打卡"} · {date}</h2>
  {#if recovery}<p class="caption secondary">请核对实际下班时间；计划时间只是建议，不会自动保存。</p>{/if}
  <label class="field">上班时间 <input type="time" step="1" bind:value={startTime} /></label>
  {#if originalStart && originalStart.date !== date}
    <p class="caption warning">原上班时间在当前时区为 {originalStart.date}；修改时间后按所选日期保存。</p>
  {/if}
  {#if entry && entry.endedAt === undefined && !recovery}
    <label class="field">记录下班时间 <input type="checkbox" bind:checked={hasEnd} /></label>
  {/if}
  {#if hasEnd}
    <label class="field">下班日期 <input type="date" bind:value={endDate} /></label>
    <label class="field">下班时间 <input type="time" step="1" bind:value={endTime} /></label>
  {/if}
  <p class="caption secondary">按当前系统时区填写；未修改的时间保留原秒数。补录或编辑不会自动生成或更新加班记录。</p>
  {#if confirmingLong}<p class="caption warning">间隔不扣除休息时段，请确认上、下班日期和时间。</p>{/if}
  <FormActions>
    {#snippet status()}{#if app.error}<p class="caption warning" role="alert">{app.error}</p>{/if}{/snippet}
    <button onclick={() => onclose(false)} disabled={saving}>取消</button>
    <button class="primary" onclick={() => save(confirmingLong)} disabled={saving || !startTime || (hasEnd && (!endDate || !endTime))}>{confirmingLong ? "确认保存" : "保存"}</button>
  </FormActions>
</section>

<style>
  .clock-editor { display: flex; flex-direction: column; gap: 8px; }
</style>
