<script lang="ts">
  import { app } from "$lib/app.svelte";
  import { recommendBonuses } from "$lib/api";
  import { formatMoney } from "$lib/format";
  import type { BonusEntry, BonusRecommendation, UserProfile } from "$lib/types";

  let { profile, year, entries }: { profile: UserProfile; year: number; entries: BonusEntry[] } = $props();
  let selected = $state<string[]>([]);
  let confirmed = $state(false);
  let loading = $state(false);
  let saving = $state(false);
  let confirming = $state(false);
  let data = $state<{ key: string; result: BonusRecommendation; profile: UserProfile } | null>(null);
  let failure = $state<{ key: string; message: string } | null>(null);
  let notice = $state("");
  const profileKey = $derived(JSON.stringify([profile, year]));
  const key = $derived(JSON.stringify([profileKey, selected, confirmed]));
  const result = $derived(data?.key === key ? data.result : null);
  const error = $derived(failure?.key === key ? failure.message : "");
  const currentId = $derived(entries.find((entry) => entry.method === "separate")?.id ?? null);

  $effect(() => {
    profileKey;
    selected = [];
    confirmed = false;
    data = null;
    failure = null;
    confirming = false;
  });

  function select(id: string, checked: boolean) {
    selected = checked ? [...new Set([...selected, id])] : selected.filter((item) => item !== id);
    notice = "";
    confirming = false;
  }

  function title(id: string | null): string {
    const item = entries.find((entry) => entry.id === id);
    return item ? `${item.name}（${item.month} 月）单独计税，其余并入` : "全部并入综合所得";
  }

  function difference(best: string, current: string): string {
    const delta = BigInt(best.replace(".", "")) - BigInt(current.replace(".", ""));
    if (delta === 0n) return "与当前记录的预计全年到手相同。";
    const absolute = delta < 0n ? -delta : delta;
    const amount = `${absolute / 100n}.${(absolute % 100n).toString().padStart(2, "0")}`;
    return `与当前记录相比，预计全年${delta > 0n ? "多" : "少"}到手 ¥ ${formatMoney(amount)}。`;
  }

  async function compare() {
    if (!selected.length || !confirmed || loading || saving || app.view?.settings.blurred) return;
    const requestKey = key;
    const snapshot = structuredClone($state.snapshot(profile));
    const candidates = [...$state.snapshot(selected)];
    loading = true;
    data = null;
    failure = null;
    notice = "";
    try {
      const value = await recommendBonuses(year, snapshot, candidates, confirmed);
      if (requestKey === key) data = { key: requestKey, result: value, profile: snapshot };
    } catch (reason) {
      if (requestKey === key) failure = { key: requestKey, message: String(reason) };
    } finally { loading = false; }
  }

  async function apply() {
    if (!result || !data || data.key !== key || saving || app.view?.settings.blurred) return;
    confirming = false;
    saving = true;
    const saved = await app.applyBonusRecommendation(year, data.profile, [...$state.snapshot(selected)], confirmed, result.best.separateBonusId);
    saving = false;
    if (saved) notice = "已更新奖金计税方式，工资估算已重算。";
    else { failure = { key, message: app.error ?? "应用推荐方案失败。" }; app.error = null; }
  }
</script>

<section class="recommendation">
  <h3>已记录奖金的计税推荐</h3>
  <p class="caption secondary">勾选确认符合全年一次性奖金单独计税条件的记录；其余按并入综合所得比较，也会比较全部并入。</p>
  {#each entries as entry (entry.id)}
    <label class="field">{entry.name} · {entry.month} 月 · ¥ {formatMoney(entry.amount)}
      <input type="checkbox" checked={selected.includes(entry.id)} onchange={(event) => select(entry.id, event.currentTarget.checked)} />
    </label>
  {/each}
  <label class="field">我确认所选记录符合资格，本年度除当前档案记录外未使用单独计税
    <input type="checkbox" bind:checked={confirmed} onchange={() => (confirming = false)} />
  </label>
  <button onclick={compare} disabled={!selected.length || !confirmed || loading || saving}>{loading ? "正在计算…" : "比较已记录奖金"}</button>
  {#if error}<p class="caption warning" role="alert">{error}</p>{/if}
  {#if result}
    <strong>推荐：{title(result.best.separateBonusId)}</strong>
    <p>{difference(result.best.scenario.annualNetCash, result.current.annualNetCash)}</p>
    <p class="caption secondary">当前记录：全年预扣 ¥ {formatMoney(result.current.annualWithholding)} · 到手 ¥ {formatMoney(result.current.annualNetCash)}</p>
    {#each result.options as option}
      <div><span>{title(option.separateBonusId)}</span><p class="caption secondary">全年预扣 ¥ {formatMoney(option.scenario.annualWithholding)} · 到手 ¥ {formatMoney(option.scenario.annualNetCash)}</p></div>
    {/each}
    {#if result.options.filter((option) => option.scenario.annualNetCash === result.best.scenario.annualNetCash).length > 1}
      <p class="caption secondary">多个方案预计到手相同；展示其中一个。</p>
    {/if}
    {#if result.leaveHolidayEstimateAffectsTax}<p class="caption warning">部分请假扣款因缺少节假日数据而估算，对比中的个税也受影响。</p>{/if}
    <p class="caption secondary">仅比较本单位全年预计预扣，不是年度汇算；不含其他单位收入。已发放奖金是否可调整须向单位和税务机关核实。</p>
    {#if result.best.separateBonusId !== currentId}
      {#if confirming}
        <p class="caption warning">这会修改本年度奖金的计税方式并重算，不会修改工资条或税务申报。请先核实能否调整已发放奖金。</p>
        <div class="actions"><button onclick={() => (confirming = false)} disabled={saving}>取消</button><button onclick={apply} disabled={saving}>确认更新计税方式</button></div>
      {:else}
        <button onclick={() => (confirming = true)} disabled={saving}>将推荐方案用于记录</button>
      {/if}
    {/if}
  {/if}
  {#if notice}<p class="caption" role="status">{notice}</p>{/if}
</section>

<style>
  .recommendation { display: flex; flex-direction: column; gap: 8px; border-top: 1px solid var(--border); padding-top: 12px; }
  .recommendation > button { align-self: flex-start; }
  .recommendation p { margin: 0; }
  .actions { display: flex; gap: 8px; }
</style>
