<script lang="ts">
  import FormActions from "$lib/components/FormActions.svelte";
  import { onMount } from "svelte";
  import { app } from "$lib/app.svelte";
  import { clockOvertimePreview } from "$lib/api";
  import { parseMoneyInput } from "$lib/format";
  import { parseHours } from "$lib/calendar-ux";
  import type { ClockOvertimePreview, OvertimeEntry } from "$lib/types";

  let { date, onclose }: { date: string; onclose: (message: string | null) => void } = $props();
  let preview = $state<ClockOvertimePreview | null>(null);
  let error = $state("");
  let hours = $state("1");
  let kind = $state<OvertimeEntry["kind"]>("weekday");
  let paidNextMonth = $state(false);
  let compensated = $state(false);
  let base = $state("");
  let multiplier = $state("");
  let acceptMissing = $state(false);
  let saving = $state(false);
  const baseValue = $derived(base.trim() ? parseMoneyInput(base) : undefined);
  const minutes = $derived(parseHours(hours, 1440));
  const valid = $derived(minutes !== null && baseValue !== null
    && (!multiplier.trim() || (/^\d+(\.\d+)?$/.test(multiplier) && /[1-9]/.test(multiplier)))
    && (!preview?.holidaysMissing || acceptMissing));

  onMount(() => {
    let active = true;
    clockOvertimePreview(date).then((result) => {
      if (!active) return;
      preview = result;
      hours = String(Math.floor(result.minutes / 60));
      kind = result.kind;
    }).catch((failure) => { if (active) error = String(failure); });
    return () => { active = false; };
  });

  async function save() {
    if (!preview || !valid || minutes === null || saving || app.view?.settings.blurred) return;
    saving = true;
    const message = await app.clockOvertime(
      structuredClone($state.snapshot(preview)), minutes, kind, paidNextMonth,
      kind === "restDay" && compensated, baseValue ?? null, multiplier.trim() || null, acceptMissing,
    );
    saving = false;
    if (message !== null) onclose(message);
  }
</script>

<section class="card clock-overtime" aria-label="从打卡估算加班">
  <h2>从打卡估算加班 · {date}</h2>
  {#if app.view?.settings.blurred}
    <p class="secondary">金额已隐藏；恢复显示后可继续核对。</p>
  {:else if error}
    <p class="warning" role="alert">{error}</p>
  {:else if !preview}
    <p class="secondary">正在估算…</p>
  {:else}
    <p class="caption secondary">工作日从计划下班时间起算；休息日按打卡间隔估算，未扣休息。请核对后保存。</p>
    {#if preview.minutes % 60 !== 0}<p class="caption secondary">估算时长按整小时向下取整，可手动调整。</p>{/if}
    <label class="field">加班小时数 <input type="text" inputmode="decimal" bind:value={hours} /></label>
    <label class="field">加班类型
      <select bind:value={kind}><option value="weekday">工作日</option><option value="restDay">休息日</option><option value="statutoryHoliday">法定假日</option></select>
    </label>
    {#if kind === "restDay"}<label class="field">已调休（不计加班费） <input type="checkbox" bind:checked={compensated} /></label>{/if}
    <label class="field">下月发放 <input type="checkbox" bind:checked={paidNextMonth} /></label>
    <label class="field">自定义月基数（元，留空使用规则） <input type="text" inputmode="decimal" bind:value={base} /></label>
    <label class="field">自定义倍数（留空使用规则） <input type="text" inputmode="decimal" bind:value={multiplier} /></label>
    {#if preview.holidaysMissing}
      <p class="caption warning">该年节假日未收录，类型按工作制估算。</p>
      <label class="field">已核对并接受估算 <input type="checkbox" bind:checked={acceptMissing} /></label>
    {/if}
    {#if !valid && (!preview.holidaysMissing || acceptMissing)}<p class="caption warning">请输入至少 1 个整小时，并检查基数和倍数。</p>{/if}
  {/if}
  <FormActions>
    {#snippet status()}{#if preview && app.error}<p class="caption warning" role="alert">{app.error}</p>{/if}{/snippet}
    <button onclick={() => onclose(null)} disabled={saving}>取消</button>
    {#if preview && !app.view?.settings.blurred}<button class="primary" onclick={save} disabled={!valid || saving}>保存加班</button>{/if}
  </FormActions>
</section>

<style>
  .clock-overtime { display: flex; flex-direction: column; gap: 8px; }
  .clock-overtime input[type="text"] { width: 110px; }
</style>
