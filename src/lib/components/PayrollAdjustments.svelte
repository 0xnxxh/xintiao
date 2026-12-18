<script lang="ts">
  import FormActions from "$lib/components/FormActions.svelte";
  import { focusHandoff } from "$lib/focus";
  import { app } from "$lib/app.svelte";
  import ConfirmAction from "$lib/components/ConfirmAction.svelte";
  import { formatMoney, parseMoneyInput } from "$lib/format";
  import type { PayrollAdjustment, UserProfile } from "$lib/types";

  let { profile }: { profile: UserProfile } = $props();
  const labels: Record<PayrollAdjustment["kind"], string> = {
    taxableAddition: "税前加项",
    deductiblePayment: "税前扣除项",
    afterTaxAddition: "税后加项",
    afterTaxDeduction: "税后扣项",
  };
  const descriptions: Record<PayrollAdjustment["kind"], string> = {
    taxableAddition: "计入税前收入和个税，不改变缴费基数。",
    deductiblePayment: "从到手现金和应纳税所得额中扣除；请自行确认可扣除资格和限额。",
    afterTaxAddition: "直接加到到手现金，不参与个税。",
    afterTaxDeduction: "直接从到手现金扣除，不减少应纳税所得额。",
  };
  let editing = $state(false);
  let expected = $state<PayrollAdjustment[] | null>(null);
  let original = $state<PayrollAdjustment | null>(null);
  let name = $state("");
  let kind = $state<PayrollAdjustment["kind"]>("taxableAddition");
  let amount = $state("");
  let fromMonth = $state(1);
  let toMonth = $state(12);
  let saving = $state(false);
  let notice = $state("");
  let error = $state("");
  const parsedAmount = $derived(parseMoneyInput(amount));
  const valid = $derived(name.trim().length > 0 && name.trim().length <= 30 && parsedAmount !== null
    && Number.isInteger(fromMonth) && fromMonth >= 1 && fromMonth <= 12
    && Number.isInteger(toMonth) && toMonth >= fromMonth && toMonth <= 12);

  function begin(entry: PayrollAdjustment | null) {
    expected = structuredClone($state.snapshot(profile.payrollAdjustments ?? null));
    original = entry ? structuredClone($state.snapshot(entry)) : null;
    name = entry?.name ?? "";
    kind = entry?.kind ?? "taxableAddition";
    amount = entry?.amount ?? "";
    fromMonth = entry?.fromMonth ?? 1;
    toMonth = entry?.toMonth ?? 12;
    notice = "";
    error = "";
    editing = true;
  }

  async function save() {
    if (!valid || !parsedAmount || saving || app.view?.settings.blurred) return;
    let id: string;
    try {
      id = original?.id ?? crypto.randomUUID();
    } catch {
      error = "无法生成项目标识，请检查系统环境。";
      return;
    }
    const entries = (expected ?? []).filter((entry) => entry.id !== original?.id);
    entries.push({ id, name: name.trim(), kind, amount: parsedAmount, fromMonth, toMonth });
    saving = true;
    error = "";
    const saved = await app.adjustmentsChanges($state.snapshot(expected), entries);
    saving = false;
    if (saved) {
      editing = false;
      notice = "已保存加减项，工资估算已更新。";
    } else {
      error = app.error ?? "保存加减项失败。";
      app.error = null;
    }
  }

  async function remove({ entry, current }: { entry: PayrollAdjustment; current: PayrollAdjustment[] | null }) {
    if (saving || app.view?.settings.blurred) return;
    saving = true;
    error = "";
    const saved = await app.adjustmentsChanges(current, (current ?? []).filter((item) => item.id !== entry.id));
    saving = false;
    if (saved) {
      editing = false;
      notice = "已删除加减项，工资估算已更新。";
    } else {
      error = app.error ?? "删除加减项失败。";
      app.error = null;
    }
  }
  const handoff = focusHandoff();
</script>

<section class="card adjustments">
  <h2>其他加减项</h2>
  {#if app.view?.settings.blurred}
    <p class="secondary">恢复显示金额后可编辑加减项。未保存的输入会保留。</p>
  {:else}
    <p class="caption secondary">每年在所选月份重复。税前扣除不自动核验资格及限额，请勿重复填写已包含在补贴或奖金中的金额。</p>
    {#if !profile.payrollAdjustments?.length}<p class="secondary">暂无其他加减项。</p>{/if}
    {#each profile.payrollAdjustments ?? [] as entry (entry.id)}
      <div class="record">
        <span>{entry.name} · {labels[entry.kind]} · 每月 ¥ {formatMoney(entry.amount)} · {entry.fromMonth}–{entry.toMonth} 月</span>
        <span class="actions"><button disabled={saving} onclick={() => begin(entry)}>编辑</button><ConfirmAction disabled={saving} message={`确定删除“${entry.name}”？工资估算会重新计算。`} snapshot={() => ({ entry: structuredClone($state.snapshot(entry)), current: structuredClone($state.snapshot(profile.payrollAdjustments ?? null)) })} onconfirm={remove} /></span>
      </div>
    {/each}
    {#if editing}
      <label class="field">项目名称 <input type="text" maxlength="30" bind:value={name} {@attach handoff.enter} /></label>
      <label class="field">类型
        <select bind:value={kind}>
          {#each Object.entries(labels) as [value, label]}<option {value}>{label}</option>{/each}
        </select>
      </label>
      <p class="caption secondary">{descriptions[kind]}</p>
      <label class="field">每月金额（元） <input type="text" inputmode="decimal" bind:value={amount} /></label>
      <label class="field">开始月份 <input type="number" min="1" max="12" bind:value={fromMonth} /></label>
      <label class="field">结束月份 <input type="number" min="1" max="12" bind:value={toMonth} /></label>
      {#if !valid}<p class="caption warning">请填写项目名称、正数金额和有效月份。</p>{/if}
      <FormActions>{#snippet status()}{#if error}<p class="caption warning" role="alert">{error}</p>{/if}{/snippet}<button disabled={saving} onclick={() => (editing = false)}>取消</button><button class="primary" disabled={!valid || saving} onclick={save}>保存加减项</button></FormActions>
    {:else}
      <button disabled={saving} onclick={() => begin(null)} data-focus-fallback {@attach handoff.leave}>添加加减项</button>
    {/if}
    {#if notice}<p class="caption" role="status">{notice}</p>{/if}
    {#if error && !editing}<p class="caption warning" role="alert">{error}</p>{/if}
  {/if}
</section>

<style>
  .adjustments { display: flex; flex-direction: column; gap: 8px; }
  .adjustments > button { align-self: flex-start; }
  .record, .actions { display: flex; justify-content: space-between; align-items: center; gap: 8px; }
  .actions { justify-content: flex-end; }
  input[type="number"], input[type="text"] { width: 140px; }
</style>
