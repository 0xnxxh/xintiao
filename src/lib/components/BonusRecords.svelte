<script lang="ts">
  import { focusHandoff } from "$lib/focus";
  import { app } from "$lib/app.svelte";
  import { compareBonus } from "$lib/api";
  import BonusRecommendation from "$lib/components/BonusRecommendation.svelte";
  import ConfirmAction from "$lib/components/ConfirmAction.svelte";
  import { formatMoney, parseMoneyInput } from "$lib/format";
  import type { BonusComparison, BonusEntry, UserProfile } from "$lib/types";

  let { profile, year }: { profile: UserProfile; year: number } = $props();
  let editing = $state(false);
  let expected = $state<BonusEntry[] | null>(null);
  let original = $state<BonusEntry | null>(null);
  let name = $state("");
  let amount = $state("");
  let month = $state(1);
  let method = $state<BonusEntry["method"]>("integrated");
  let eligible = $state(false);
  let saving = $state(false);
  let notice = $state("");
  let comparing = $state(false);
  let comparisonFailure = $state<{ key: string; message: string } | null>(null);
  let comparisonData = $state<{ key: string; value: BonusComparison } | null>(null);
  const parsedAmount = $derived(parseMoneyInput(amount));
  const records = $derived((profile.bonusEntries ?? []).filter((entry) => entry.year === year));
  const hasSeparate = $derived(records.some((entry) => entry.method === "separate" && entry.id !== original?.id));
  const basicValid = $derived(name.trim() !== "" && parsedAmount !== null && Number.isInteger(month) && month >= 1 && month <= 12);
  const valid = $derived(basicValid && (method !== "separate" || (eligible && !hasSeparate)));
  const comparisonKey = $derived(JSON.stringify([profile, year, amount, month, eligible, app.view?.settings.blurred]));
  const comparison = $derived(editing && !original && comparisonData?.key === comparisonKey ? comparisonData.value : null);
  const comparisonError = $derived(comparisonFailure?.key === comparisonKey ? comparisonFailure.message : "");

  function begin(entry: BonusEntry | null) {
    app.error = null;
    notice = "";
    expected = structuredClone($state.snapshot(profile.bonusEntries ?? null));
    original = entry ? structuredClone($state.snapshot(entry)) : null;
    name = entry?.name ?? "";
    amount = entry?.amount ?? "";
    month = entry?.month ?? 1;
    method = entry?.method ?? "integrated";
    eligible = false;
    comparisonData = null;
    comparisonFailure = null;
    editing = true;
  }

  async function save(selectedMethod = method) {
    if (!basicValid || !parsedAmount || saving || app.view?.settings.blurred
      || (selectedMethod === "separate" && (!eligible || hasSeparate))) return;
    let id: string;
    try {
      id = original?.id ?? crypto.randomUUID();
    } catch {
      app.error = "无法生成奖金记录标识，请检查系统环境。";
      return;
    }
    const next = (expected ?? []).filter((entry) => entry.id !== original?.id);
    next.push({ id, year, month, name: name.trim(), amount: parsedAmount, method: selectedMethod });
    saving = true;
    const saved = await app.bonusChanges($state.snapshot(expected), next);
    saving = false;
    if (saved) {
      editing = false;
      notice = "已保存奖金，工资估算已更新。";
    }
  }

  async function compare() {
    if (!parsedAmount || !eligible || hasSeparate || original || comparing || app.view?.settings.blurred) return;
    const key = comparisonKey;
    const currentProfile = structuredClone($state.snapshot(profile));
    comparing = true;
    comparisonFailure = null;
    comparisonData = null;
    try {
      const value = await compareBonus(year, currentProfile, parsedAmount, month, eligible);
      if (key === comparisonKey && editing) comparisonData = { key, value };
    } catch (reason) {
      if (key === comparisonKey && editing) comparisonFailure = { key, message: String(reason) };
    } finally {
      comparing = false;
    }
  }

  async function remove({ entry, current }: { entry: BonusEntry; current: BonusEntry[] | null }) {
    if (saving || app.view?.settings.blurred) return;
    const next = (current ?? []).filter((item) => item.id !== entry.id);
    saving = true;
    const saved = await app.bonusChanges(current, next);
    saving = false;
    if (saved) {
      editing = false;
      notice = "已删除奖金，工资估算已更新。";
    }
  }
  const handoff = focusHandoff();
</script>

<section class="card bonuses">
  <h2>{year} 年奖金</h2>
  {#if app.view?.settings.blurred}
    <p class="secondary">金额已隐藏；恢复显示后可管理奖金。未保存的输入仍保留。</p>
  {:else}
    <p class="caption secondary">奖金按发放月计入工资估算，不改变缴费基数；请勿重复填写已包含在其他加项中的奖金。</p>
    {#if records.length === 0}<p class="secondary">暂无奖金记录。</p>{/if}
    {#each records as entry (entry.id)}
      <div class="record">
        <span>{entry.month} 月 · {entry.name} · ¥ {formatMoney(entry.amount)} · {entry.method === "separate" ? "单独计税" : "并入综合所得"}</span>
        <div class="actions"><button onclick={() => begin(entry)} disabled={saving}>编辑</button><ConfirmAction disabled={saving} message={`确定删除“${entry.name}”？工资估算会重新计算。`} snapshot={() => ({ entry: structuredClone($state.snapshot(entry)), current: structuredClone($state.snapshot(profile.bonusEntries ?? null)) })} onconfirm={remove} /></div>
      </div>
    {/each}
    {#if !editing}
      <button onclick={() => begin(null)} disabled={saving} data-focus-fallback {@attach handoff.leave}>添加奖金</button>
    {:else}
      <label class="field">奖金名称 <input type="text" bind:value={name} {@attach handoff.enter} /></label>
      <label class="field">发放月份 <input type="number" min="1" max="12" bind:value={month} /></label>
      <label class="field">税前奖金（元） <input type="text" inputmode="decimal" bind:value={amount} /></label>
      <label class="field">计税方式
        <select bind:value={method}><option value="integrated">并入综合所得</option><option value="separate">单独计税</option></select>
      </label>
      {#if hasSeparate}
        <p class="caption warning">本年已有另一笔单独计税奖金，不能再保存或试算另一笔。</p>
      {:else if method === "separate" || !original}
        <label class="field">已核实符合全年一次性奖金单独计税条件及本年度使用情况 <input type="checkbox" bind:checked={eligible} /></label>
        <p class="caption secondary">同一年只能有一笔单独计税；适用期限以已收录政策为准。</p>
      {/if}
      {#if !valid}<p class="caption warning">请填写名称、有效月份和正数金额；选择单独计税时须先确认资格。</p>{/if}
      {#if !original}
        <p class="caption secondary">试算额外的一笔奖金，不会自动保存；请勿重复填写已有奖金。</p>
        <button onclick={compare} disabled={!parsedAmount || !eligible || hasSeparate || comparing || month < 1 || month > 12 || !Number.isInteger(month)}>{comparing ? "正在计算…" : "对比计税方式"}</button>
        {#if comparisonError}<p class="caption warning" role="alert">{comparisonError}</p>{/if}
      {/if}
      {#if comparison}
        <div class="comparison">
          <h3>全年预计对比</h3>
          <div class="scenarios">
            <div><strong>并入综合所得</strong><p>预扣个税 ¥ {formatMoney(comparison.integrated.annualWithholding)}</p><p>到手现金 ¥ {formatMoney(comparison.integrated.annualNetCash)}</p></div>
            <div><strong>单独计税</strong><p>预扣个税 ¥ {formatMoney(comparison.separate.annualWithholding)}</p><p>到手现金 ¥ {formatMoney(comparison.separate.annualNetCash)}</p></div>
          </div>
          <p class="caption secondary">单独计税的奖金预扣税额 ¥ {formatMoney(comparison.separateTax)}。全年个税为本单位逐月预计预扣额之和，不是年度汇算结果。</p>
          {#if comparison.nearestSafeAmount}<p class="caption warning">奖金处于税后倒挂区间，较近的税后不低于前一档上限的金额为 ¥ {formatMoney(comparison.nearestSafeAmount)}；这不代表单位可调整奖金。</p>{/if}
          {#if comparison.leaveHolidayEstimateAffectsTax}<p class="caption warning">部分请假扣款因缺少节假日数据而估算，对比中的个税也受影响。</p>{/if}
          <div class="actions"><button disabled={!basicValid || saving} onclick={() => save("integrated")}>按并入综合所得保存</button><button disabled={!basicValid || saving} onclick={() => save("separate")}>按单独计税保存</button></div>
        </div>
      {/if}
      <div class="actions"><button onclick={() => (editing = false)} disabled={saving}>取消</button><button class="primary" onclick={() => save()} disabled={!valid || saving}>保存奖金</button></div>
    {/if}
    {#if notice}<p class="caption" role="status">{notice}</p>{/if}
    {#if app.error}<p class="caption warning" role="alert">{app.error}</p>{/if}
    {#if records.length}<BonusRecommendation {profile} {year} entries={records} />{/if}
  {/if}
</section>

<style>
  .bonuses { display: flex; flex-direction: column; gap: 8px; }
  .bonuses > button { align-self: flex-start; }
  .record { display: flex; justify-content: space-between; align-items: center; gap: 8px; }
  .actions { display: flex; justify-content: flex-end; gap: 8px; }
  .comparison { display: flex; flex-direction: column; gap: 8px; }
  .scenarios { display: grid; grid-template-columns: repeat(auto-fit, minmax(200px, 1fr)); gap: 12px; }
  .scenarios p { margin: 4px 0; }
  input[type="number"] { width: 100px; }
</style>
