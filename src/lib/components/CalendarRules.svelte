<script lang="ts">
  import { untrack } from "svelte";
  import { app } from "$lib/app.svelte";
  import ConfirmAction from "$lib/components/ConfirmAction.svelte";
  import { parseMoneyInput, parsePercentRate, rateToPercent } from "$lib/format";
  import { parseHours } from "$lib/calendar-ux";
  import type { CustomLeaveType, LeaveRules, OvertimeRules, UserProfile } from "$lib/types";

  let { profile, today }: { profile: UserProfile; today: string } = $props();
  const defaultLeave: LeaveRules = {
    dayDivisor: "standard", personalPaymentRate: "0", unpaidPaymentRate: "0", sickPaymentRate: "0.6", paidPaymentRate: "1",
  };
  const defaultOvertime: OvertimeRules = {
    unit: "hour", weekdayThresholdMinutes: 60, weekdayMultiplier: "1.5", restDayMultiplier: "2", statutoryMultiplier: "3",
  };
  let expectedLeave = $state<LeaveRules | null>(untrack(() => profile.leaveRules ? structuredClone($state.snapshot(profile.leaveRules)) : null));
  let expectedOvertime = $state<OvertimeRules | null>(untrack(() => profile.overtimeRules ? structuredClone($state.snapshot(profile.overtimeRules)) : null));
  let leave = $state<LeaveRules>(untrack(() => structuredClone($state.snapshot(expectedLeave ?? defaultLeave))));
  let overtime = $state<OvertimeRules>(untrack(() => structuredClone($state.snapshot(expectedOvertime ?? defaultOvertime))));
  overtime.unit = "hour";
  let personalPercent = $state(untrack(() => rateToPercent(leave.personalPaymentRate)));
  let unpaidPercent = $state(untrack(() => rateToPercent(leave.unpaidPaymentRate)));
  let sickPercent = $state(untrack(() => rateToPercent(leave.sickPaymentRate)));
  let paidPercent = $state(untrack(() => rateToPercent(leave.paidPaymentRate)));
  let tiers = $state(untrack(() => (leave.sickTiers ?? []).map((tier) => ({ startDay: tier.startDay, percent: rateToPercent(tier.paymentRate) }))));
  let weekdayThreshold = $state(untrack(() => String(Math.round(overtime.weekdayThresholdMinutes / 60))));
  let dailyCap = $state(untrack(() => overtime.dailyCapMinutes === undefined ? "" : String(Math.max(1, Math.round(overtime.dailyCapMinutes / 60)))));
  let monthlyCap = $state(untrack(() => overtime.monthlyCapMinutes === undefined ? "" : String(Math.max(1, Math.round(overtime.monthlyCapMinutes / 60)))));
  let base = $state(untrack(() => overtime.fixedBase ?? ""));
  let missingConfirmed = $state(false);
  let busy = $state(false);
  let notice = $state("");
  let typeName = $state("");
  let typePercent = $state("100");
  let editingType = $state<CustomLeaveType | null>(null);

  const leaveRates = $derived([personalPercent, unpaidPercent, sickPercent, paidPercent].map(parsePercentRate));
  const tierRates = $derived(tiers.map((tier) => parsePercentRate(tier.percent)));
  const tiersValid = $derived(tiers.every((tier, index) =>
    Number.isInteger(tier.startDay) && tier.startDay > (index ? tiers[index - 1].startDay : 1) && tierRates[index] !== null,
  ));
  const baseValue = $derived(base.trim() ? parseMoneyInput(base) : undefined);
  const typeRate = $derived(parsePercentRate(typePercent));

  function cap(value: string, maximum: number): number | undefined | null {
    if (!value.trim()) return undefined;
    return parseHours(value, maximum);
  }
  function positive(value: string): boolean {
    return /^\d+(\.\d+)?$/.test(value) && /[1-9]/.test(value);
  }
  const dailyValue = $derived(cap(dailyCap, 1440));
  const monthlyValue = $derived(cap(monthlyCap, 44640));
  const thresholdValue = $derived(parseHours(weekdayThreshold, 1440, true));
  const convertedOvertime = $derived(!!expectedOvertime && (expectedOvertime.unit !== "hour"
    || expectedOvertime.weekdayThresholdMinutes % 60 !== 0
    || (expectedOvertime.dailyCapMinutes ?? 0) % 60 !== 0 || (expectedOvertime.monthlyCapMinutes ?? 0) % 60 !== 0));
  const overtimeValid = $derived(
    thresholdValue !== null && dailyValue !== null && monthlyValue !== null && baseValue !== null
      && positive(overtime.weekdayMultiplier) && positive(overtime.restDayMultiplier) && positive(overtime.statutoryMultiplier),
  );
  const leaveValid = $derived(leaveRates.every((rate) => rate !== null) && tiersValid);

  async function saveLeave() {
    if (!leaveValid || busy || app.view?.settings.blurred) return;
    const updated: LeaveRules = {
      ...$state.snapshot(leave),
      personalPaymentRate: leaveRates[0]!, unpaidPaymentRate: leaveRates[1]!,
      sickPaymentRate: leaveRates[2]!, paidPaymentRate: leaveRates[3]!,
      sickTiers: tiers.length ? tiers.map((tier, index) => ({ startDay: tier.startDay, paymentRate: tierRates[index]! })) : undefined,
    };
    busy = true;
    notice = (await app.calendar(today, today, {
      type: "setLeaveRules", expected: $state.snapshot(expectedLeave), updated, acceptMissingHolidays: missingConfirmed,
    })) ?? "";
    if (notice) expectedLeave = structuredClone(updated);
    busy = false;
  }

  async function saveOvertime() {
    if (!overtimeValid || busy || app.view?.settings.blurred) return;
    const updated: OvertimeRules = {
      ...$state.snapshot(overtime),
      weekdayThresholdMinutes: thresholdValue!,
      dailyCapMinutes: dailyValue ?? undefined,
      monthlyCapMinutes: monthlyValue ?? undefined,
      fixedBase: baseValue ?? undefined,
    };
    busy = true;
    notice = (await app.calendar(today, today, {
      type: "setOvertimeRules", expected: $state.snapshot(expectedOvertime), updated,
    })) ?? "";
    if (notice) expectedOvertime = structuredClone(updated);
    busy = false;
  }

  let typeNameInput = $state<HTMLInputElement>();

  function beginEdit(item: CustomLeaveType) {
    typeNameInput?.focus();
    editingType = structuredClone($state.snapshot(item));
    typeName = item.name;
    typePercent = rateToPercent(item.paymentRate);
    notice = "";
    app.error = null;
  }

  async function saveType() {
    if (!typeRate || !typeName.trim() || busy || app.view?.settings.blurred) return;
    busy = true;
    const action = editingType
      ? { type: "editLeaveType" as const, expected: $state.snapshot(editingType), updated: { ...$state.snapshot(editingType), name: typeName, paymentRate: typeRate } }
      : { type: "createLeaveType" as const, name: typeName, paymentRate: typeRate };
    notice = (await app.calendar(today, today, action)) ?? "";
    if (notice) { editingType = null; typeName = ""; typePercent = "100"; }
    busy = false;
  }

  async function removeType(item: CustomLeaveType) {
    if (busy || app.view?.settings.blurred) return;
    busy = true;
    notice = (await app.calendar(today, today, { type: "removeLeaveType", expected: structuredClone($state.snapshot(item)) })) ?? "";
    if (notice && editingType?.id === item.id) { editingType = null; typeName = ""; typePercent = "100"; }
    busy = false;
  }
</script>

<section class="card rules">
  <h2>请假与加班规则</h2>
  {#if app.view?.settings.blurred}<p class="secondary">金额已隐藏；恢复显示后可编辑规则。未保存的输入仍保留。</p>{/if}
  {#if notice}<p class="caption" role="status">{notice}</p>{/if}
  {#if app.error}<p class="caption warning" role="alert">{app.error}</p>{/if}
  {#if !app.view?.settings.blurred}
    <details>
      <summary>请假规则</summary>
      <div class="fields">
        <label class="field">日工资除数
          <select bind:value={leave.dayDivisor}><option value="standard">21.75 天</option><option value="scheduledWorkdays">当月计划工作日</option></select>
        </label>
        <label class="field">事假支付比例（%） <input type="text" inputmode="decimal" bind:value={personalPercent} /></label>
        <label class="field">无薪假支付比例（%） <input type="text" inputmode="decimal" bind:value={unpaidPercent} /></label>
        <label class="field">病假基础支付比例（%） <input type="text" inputmode="decimal" bind:value={sickPercent} /></label>
        <label class="field">带薪假支付比例（%） <input type="text" inputmode="decimal" bind:value={paidPercent} /></label>
        <h3>病假分档</h3>
        <p class="caption secondary">从本次病假起始日按自然日计算；起始天数须大于 1，且按顺序递增。</p>
        {#each tiers as tier, index (index)}
          <div class="tier">
            <label>第 <input type="number" min="2" bind:value={tier.startDay} /> 天起</label>
            <label>支付 <input type="text" inputmode="decimal" bind:value={tier.percent} /> %</label>
            <button type="button" onclick={() => (tiers = tiers.filter((_, position) => position !== index))}>删除分档</button>
          </div>
        {/each}
        <button type="button" onclick={() => tiers.push({ startDay: tiers.length ? tiers[tiers.length - 1].startDay + 1 : 2, percent: sickPercent })}>添加分档</button>
        <label class="field">缺少节假日时，已核对并接受按工作制估算 <input type="checkbox" bind:checked={missingConfirmed} /></label>
        {#if !leaveValid}<p class="caption warning">比例须在 0% 至 100% 之间，病假分档起始天数须递增。</p>{/if}
        <button class="primary save" disabled={busy || !leaveValid} onclick={saveLeave}>保存请假规则</button>
      </div>
    </details>
    <details>
      <summary>加班规则</summary>
      <div class="fields">
        <p class="caption secondary">计费单位：1 小时</p>
        {#if convertedOvertime}<p class="caption secondary">原规则已调整为整小时，保存后生效。</p>{/if}
        <label class="field">工作日最低时长（小时） <input type="text" inputmode="decimal" bind:value={weekdayThreshold} /></label>
        <label class="field">每日封顶（小时，留空不限） <input type="text" inputmode="decimal" bind:value={dailyCap} /></label>
        <label class="field">每月封顶（小时，留空不限） <input type="text" inputmode="decimal" bind:value={monthlyCap} /></label>
        <label class="field">固定月基数（元，留空用月薪） <input type="text" inputmode="decimal" bind:value={base} /></label>
        <label class="field">工作日倍数 <input type="text" inputmode="decimal" bind:value={overtime.weekdayMultiplier} /></label>
        <label class="field">休息日倍数 <input type="text" inputmode="decimal" bind:value={overtime.restDayMultiplier} /></label>
        <label class="field">法定假日倍数 <input type="text" inputmode="decimal" bind:value={overtime.statutoryMultiplier} /></label>
        {#if !overtimeValid}<p class="caption warning">时长请输入整小时；请检查封顶、基数和倍数。</p>{/if}
        <button class="primary save" disabled={busy || !overtimeValid} onclick={saveOvertime}>保存加班规则</button>
      </div>
    </details>
    <details>
      <summary>自定义请假类型</summary>
      <div class="fields">
        <p class="caption secondary">修改或删除类型不会改变已有请假记录中的名称和支付比例。</p>
        {#each profile.customLeaveTypes ?? [] as item (item.id)}
          <div class="type-row">
            <span>{item.name} · 支付 {rateToPercent(item.paymentRate)}%</span>
            <span><button disabled={busy} onclick={() => beginEdit(item)}>编辑</button> <ConfirmAction disabled={busy} message={`删除“${item.name}”？已有请假记录会保留记录时的名称和比例。`} snapshot={() => structuredClone($state.snapshot(item))} onconfirm={removeType} /></span>
          </div>
        {/each}
        <h3>{editingType ? "编辑类型" : "新增类型"}</h3>
        <label class="field">名称 <input type="text" maxlength="30" bind:value={typeName} bind:this={typeNameInput} /></label>
        <label class="field">支付比例（%） <input type="text" inputmode="decimal" bind:value={typePercent} /></label>
        {#if !typeRate}<p class="caption warning">比例须在 0% 至 100% 之间。</p>{/if}
        <div class="actions">
          {#if editingType}<button onclick={() => { editingType = null; typeName = ""; typePercent = "100"; }}>取消编辑</button>{/if}
          <button class="primary" disabled={busy || !typeName.trim() || !typeRate} onclick={saveType}>{editingType ? "保存类型" : "添加类型"}</button>
        </div>
      </div>
    </details>
  {/if}
</section>

<style>
  .rules, .fields { display: flex; flex-direction: column; gap: 8px; }
  summary { cursor: pointer; color: var(--brand); font-weight: 600; padding: 5px 0; }
  .fields { padding: 8px 0 12px; }
  .fields input[type="text"], .fields input[type="number"] { width: 140px; }
  .tier, .type-row, .actions { display: flex; align-items: center; justify-content: space-between; gap: 8px; flex-wrap: wrap; }
  .tier input[type="text"], .tier input[type="number"] { width: 75px; }
  .save { align-self: flex-end; }
  .actions { justify-content: flex-end; }
</style>
