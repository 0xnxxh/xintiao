<script lang="ts">
  import FormActions from "$lib/components/FormActions.svelte";
  import { untrack } from "svelte";
  import { app } from "$lib/app.svelte";
  import { sickPreview } from "$lib/api";
  import { parseMoneyInput, parsePercentRate, rateToPercent } from "$lib/format";
  import { parseHours } from "$lib/calendar-ux";
  import type { LeaveDuration, LeaveEntry, LeaveKind, OvertimeEntry, SickPreview, UserProfile } from "$lib/types";
  import SickPayPreview from "./SickPayPreview.svelte";

  let { editing, profile, onclose }: {
    editing: { type: "leave"; entry: LeaveEntry } | { type: "overtime"; entry: OvertimeEntry };
    profile: UserProfile;
    onclose: (message: string | null) => void;
  } = $props();

  const leave = untrack(() => editing.type === "leave" ? editing.entry : null);
  const overtime = untrack(() => editing.type === "overtime" ? editing.entry : null);
  let typeChoice = $state(leave?.kind === "custom" ? `custom:${leave.customTypeID}` : leave?.kind ?? "personal");
  let durationChoice = $state<"fullDay" | "halfDay" | "hours">(
    leave && "minutes" in leave.duration ? "hours" : leave && "halfDay" in leave.duration ? "halfDay" : "fullDay",
  );
  let leaveHours = $state(leave && "minutes" in leave.duration ? String(Math.max(1, Math.round(leave.duration.minutes._0 / 60))) : "1");
  let percent = $state(leave ? rateToPercent(leave.paymentRate) : "0");
  let overtimeHours = $state(String(Math.max(1, Math.round((overtime?.minutes ?? 60) / 60))));
  let overtimeKind = $state<OvertimeEntry["kind"]>(overtime?.kind ?? "weekday");
  let compensated = $state(overtime?.isCompensated ?? false);
  let nextMonth = $state(overtime?.paidNextMonth ?? false);
  let base = $state(overtime?.baseOverride ?? "");
  let multiplier = $state(overtime?.multiplier ?? "");
  let sickConfirmed = $state(false);
  let useSickMinimum = $state(!!leave?.minimumSickMonthlyPay);
  let sickPreviewResult = $state<SickPreview | null>(null);
  let sickPreviewError = $state("");
  let sickPreviewLoading = $state(false);
  let saving = $state(false);

  const rate = $derived(parsePercentRate(percent));
  const customTypes = $derived(profile.customLeaveTypes ?? []);
  const missingOriginalType = $derived(
    leave?.kind === "custom" && leave.customTypeID && !customTypes.some((item) => item.id === leave.customTypeID),
  );
  const baseValue = $derived(base.trim() === "" ? undefined : parseMoneyInput(base));
  const multiplierValid = $derived(multiplier.trim() === "" || (/^\d+(\.\d+)?$/.test(multiplier) && /[1-9]/.test(multiplier)));
  const leaveMinutes = $derived(parseHours(leaveHours, 1440));
  const minutes = $derived(parseHours(overtimeHours, 1440));
  const validLeave = $derived(
    rate !== null && (durationChoice !== "hours" || leaveMinutes !== null)
      && (typeChoice !== "sick" || (sickConfirmed && !!sickPreviewResult
        && (!useSickMinimum || !!leave?.minimumSickMonthlyPay
          || sickPreviewResult.days.every((day) => !!day.guidance && !day.floorAboveSalary)))),
  );
  const validOvertime = $derived(
    minutes !== null && baseValue !== null && multiplierValid,
  );

  $effect(() => {
    const active = !!leave && typeChoice === "sick" && !app.view?.settings.blurred;
    const selectedRate = rate;
    profile;
    useSickMinimum;
    sickConfirmed = false;
    sickPreviewResult = null;
    sickPreviewError = "";
    sickPreviewLoading = false;
    if (!active || !leave || !selectedRate || (durationChoice === "hours" && leaveMinutes === null)) return;
    const selectedDuration: LeaveDuration = durationChoice === "hours"
      ? { minutes: { _0: leaveMinutes! } }
      : durationChoice === "halfDay" ? { halfDay: {} } : { fullDay: {} };
    let cancelled = false;
    sickPreviewLoading = true;
    sickPreview({
      start: leave.date, end: leave.date, duration: selectedDuration, paymentRate: selectedRate,
      includeRestDays: true, expectedEntry: structuredClone($state.snapshot(leave)),
    }).then((result) => {
      if (!cancelled) sickPreviewResult = result;
    }).catch((error) => {
      if (!cancelled) sickPreviewError = String(error);
    }).finally(() => {
      if (!cancelled) sickPreviewLoading = false;
    });
    return () => { cancelled = true; };
  });

  function changeType(value: string) {
    typeChoice = value;
    sickConfirmed = false;
    useSickMinimum = value === "sick" && !!leave?.minimumSickMonthlyPay;
    if (value.startsWith("custom:")) {
      const id = value.slice(7);
      if (id === leave?.customTypeID) percent = rateToPercent(leave.paymentRate);
      else {
        const selected = customTypes.find((item) => item.id === id);
        if (selected) percent = rateToPercent(selected.paymentRate);
      }
    } else {
      const defaults: Record<string, string> = { personal: "0", unpaid: "0", sick: "0.6", paid: "1" };
      const rules = profile.leaveRules as Record<string, string> | undefined;
      percent = rateToPercent(rules?.[`${value}PaymentRate`] ?? defaults[value]);
    }
  }

  async function save() {
    if (saving || app.view?.settings.blurred) return;
    saving = true;
    let message: string | null = null;
    if (leave && validLeave && rate) {
      const duration: LeaveDuration = durationChoice === "hours"
        ? { minutes: { _0: leaveMinutes! } }
        : durationChoice === "halfDay" ? { halfDay: {} } : { fullDay: {} };
      const isCustom = typeChoice.startsWith("custom:");
      const customId = isCustom ? typeChoice.slice(7) : undefined;
      const custom = customTypes.find((item) => item.id === customId);
      const customName = customId === leave.customTypeID ? leave.customTypeName : custom?.name;
      if (isCustom && !customName) {
        app.error = "自定义请假类型已变化，请重新选择。";
        saving = false;
        return;
      }
      const updated: LeaveEntry = {
        ...leave,
        kind: isCustom ? "custom" : typeChoice as LeaveKind,
        duration,
        paymentRate: rate,
        customTypeID: customId,
        customTypeName: isCustom ? customName : undefined,
        minimumSickMonthlyPay: typeChoice === "sick" && useSickMinimum ? leave.minimumSickMonthlyPay : undefined,
      };
      message = await app.calendar(leave.date, leave.date, {
        type: "editLeave", expected: leave, updated,
        expectedSickPreview: typeChoice === "sick" && useSickMinimum && !leave.minimumSickMonthlyPay && sickPreviewResult
          ? structuredClone($state.snapshot(sickPreviewResult)) : undefined,
      });
    } else if (overtime && validOvertime) {
      const updated: OvertimeEntry = {
        ...overtime,
        minutes: minutes!,
        kind: overtimeKind,
        isCompensated: overtimeKind === "restDay" && compensated,
        paidNextMonth: nextMonth,
        baseOverride: baseValue ?? undefined,
        multiplier: multiplier.trim() || undefined,
      };
      message = await app.calendar(overtime.date, overtime.date, { type: "editOvertime", expected: overtime, updated });
    }
    saving = false;
    if (message !== null) onclose(message);
  }
</script>

<section class="card record-editor" aria-label="编辑记录">
  <h2>编辑{leave ? "请假" : "加班"} · {editing.entry.date}</h2>
  {#if app.view?.settings.blurred}
    <p class="secondary">金额已隐藏；恢复显示后可继续编辑。未保存的输入仍保留。</p>
    <button onclick={() => onclose(null)}>取消编辑</button>
  {:else}
  {#if leave}
    <label class="field">类型
      <select value={typeChoice} onchange={(event) => changeType(event.currentTarget.value)}>
        <option value="personal">事假</option><option value="unpaid">无薪假</option><option value="sick">病假</option><option value="paid">带薪假</option>
        {#each customTypes as item (item.id)}<option value={`custom:${item.id}`}>{item.name}</option>{/each}
        {#if missingOriginalType}<option value={`custom:${leave.customTypeID}`}>{leave.customTypeName}（类型已删除）</option>{/if}
      </select>
    </label>
    <label class="field">时长
      <select bind:value={durationChoice}><option value="fullDay">全天</option><option value="halfDay">半天</option><option value="hours">按小时</option></select>
    </label>
    {#if durationChoice === "hours"}
      <label class="field">小时数 <input type="text" inputmode="decimal" bind:value={leaveHours} /></label>
      {#if leave && "minutes" in leave.duration && leave.duration.minutes._0 % 60 !== 0}<p class="caption secondary">原时长已取整，保存后生效。</p>{/if}
      {#if leaveMinutes === null}<p class="caption warning">请输入整小时，最多 24 小时。</p>{/if}
    {/if}
    <label class="field">支付比例（%） <input type="text" inputmode="decimal" bind:value={percent} /></label>
    {#if !rate}<p class="caption warning">比例须在 0% 至 100% 之间。</p>{/if}
    {#if typeChoice === "sick"}
      <label class="field">按参考下限减少病假扣款 <input type="checkbox" bind:checked={useSickMinimum} /></label>
      {#if leave.minimumSickMonthlyPay && useSickMinimum}
        <p class="caption secondary">使用本记录已保存的月参考下限 ¥ {leave.minimumSickMonthlyPay}，不随政策更新改变。</p>
      {:else}
        <p class="caption secondary">按最低工资的 80% 计算参考下限，仅减少扣款，不补足月薪；请核对当地及单位规则。</p>
      {/if}
      {#if sickPreviewLoading}<p class="caption secondary">正在计算病假预览…</p>{/if}
      {#if sickPreviewError}<p class="caption warning" role="alert">{sickPreviewError}</p>{/if}
      {#if sickPreviewResult}
        <SickPayPreview preview={sickPreviewResult} />
        {#if useSickMinimum && !leave.minimumSickMonthlyPay && sickPreviewResult.days.some((day) => !day.guidance || day.floorAboveSalary)}
          <p class="caption warning">缺少最低工资数据或下限高于月薪，不能应用参考下限。</p>
        {/if}
      {/if}
      <label class="field">已核对病假支付比例适用于本人 <input type="checkbox" bind:checked={sickConfirmed} /></label>
    {/if}
  {:else}
    <label class="field">加班小时数 <input type="text" inputmode="decimal" bind:value={overtimeHours} /></label>
    {#if overtime && overtime.minutes % 60 !== 0}<p class="caption secondary">原时长已取整，保存后生效。</p>{/if}
    {#if minutes === null}<p class="caption warning">请输入整小时，最多 24 小时。</p>{/if}
    <label class="field">加班类型
      <select bind:value={overtimeKind}><option value="weekday">工作日</option><option value="restDay">休息日</option><option value="statutoryHoliday">法定假日</option></select>
    </label>
    {#if overtimeKind === "restDay"}<label class="field">已调休（不计加班费） <input type="checkbox" bind:checked={compensated} /></label>{/if}
    <label class="field">下月发放 <input type="checkbox" bind:checked={nextMonth} /></label>
    <label class="field">自定义月基数（元，留空使用规则） <input type="text" inputmode="decimal" bind:value={base} /></label>
    <label class="field">自定义倍数（留空使用规则） <input type="text" inputmode="decimal" bind:value={multiplier} /></label>
    {#if baseValue === null || !multiplierValid}<p class="caption warning">自定义基数和倍数须为正数；基数最多两位小数。</p>{/if}
  {/if}
  <FormActions>
    {#snippet status()}{#if app.error}<p class="caption warning" role="alert">{app.error}</p>{/if}{/snippet}
    <button onclick={() => onclose(null)} disabled={saving}>取消</button>
    <button class="primary" onclick={save} disabled={saving || !!app.view?.settings.blurred || (leave ? !validLeave : !validOvertime)}>保存修改</button>
  </FormActions>
  {/if}
</section>

<style>
  .record-editor { display: flex; flex-direction: column; gap: 8px; }
  .record-editor input[type="text"] { width: 140px; }
</style>
