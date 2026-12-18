<script lang="ts">
  import { untrack } from "svelte";
  import { app } from "$lib/app.svelte";
  import { whatIf } from "$lib/api";
  import { formatMoney, parseMoneyInput, parsePercentRate } from "$lib/format";
  import type { UserProfile, WhatIfComparison, WhatIfTotals } from "$lib/types";

  let { profile, year }: { profile: UserProfile; year: number } = $props();
  let cityId = $state(untrack(() => profile.cityID));
  let salaryText = $state("");
  let housingText = $state("");
  let salaryFromMonth = $state(untrack(() => profile.startYear !== undefined && profile.startYear < year ? 1 : profile.startMonth));
  let result = $state<WhatIfComparison | null>(null);
  let error = $state("");
  let loading = $state(false);
  let request = 0;
  const salary = $derived(salaryText.trim() ? parseMoneyInput(salaryText) : undefined);
  const housing = $derived(housingText.trim() ? parsePercentRate(housingText.trim()) : undefined);
  const valid = $derived(salary !== null && housing !== null && Number.isInteger(salaryFromMonth)
    && salaryFromMonth >= 1 && salaryFromMonth <= 12 && !!cityId);
  const rows: [keyof WhatIfTotals, string][] = [
    ["gross", "税前收入"], ["employeeInsurance", "个人五险一金"], ["tax", "预扣个税"],
    ["netCash", "到手现金"], ["housingFundDeposit", "公积金入账"],
  ];

  $effect(() => {
    cityId; salaryText; housingText; salaryFromMonth; profile; year; app.view?.settings.blurred;
    request += 1;
    result = null;
    error = "";
    loading = false;
  });

  function difference(current: string, hypothetical: string): string {
    function fen(value: string): bigint {
      const negative = value.startsWith("-");
      const [whole, fraction = ""] = (negative ? value.slice(1) : value).split(".");
      const amount = BigInt(whole) * 100n + BigInt(fraction.padEnd(2, "0").slice(0, 2));
      return negative ? -amount : amount;
    }
    const delta = fen(hypothetical) - fen(current);
    const absolute = delta < 0n ? -delta : delta;
    const text = `${delta < 0n ? "-" : ""}${absolute / 100n}.${(absolute % 100n).toString().padStart(2, "0")}`;
    return `${delta > 0n ? "+" : ""}${formatMoney(text)}`;
  }

  async function compare() {
    if (!valid || loading || app.view?.settings.blurred) return;
    const currentRequest = ++request;
    loading = true;
    error = "";
    result = null;
    try {
      const comparison = await whatIf(year, structuredClone($state.snapshot(profile)), cityId, salary ?? null, salaryFromMonth, housing ?? null);
      if (request === currentRequest) result = comparison;
    } catch (reason) {
      if (request === currentRequest) error = String(reason);
    } finally {
      if (request === currentRequest) loading = false;
    }
  }
</script>

<section class="card what-if">
  <h2>假如 · {year} 年方案对比</h2>
  {#if app.view?.settings.blurred}
    <p class="secondary">金额已隐藏，恢复显示后可使用试算。未保存的输入会保留。</p>
  {:else}
    <p class="caption secondary">试算不保存档案，仅比较本年在本单位可计算月份。换城市时使用新城市默认缴费设置，不模拟年中换城或换工作。</p>
    <label class="field">假设城市
      <select bind:value={cityId}>{#each app.view?.cities ?? [] as city (city.id)}<option value={city.id}>{city.name}</option>{/each}</select>
    </label>
    <label class="field">假设税前月薪（元） <input type="text" inputmode="decimal" bind:value={salaryText} placeholder="留空沿用现有调薪" /></label>
    <label class="field">假设月薪生效月份 <input type="number" min="1" max="12" bind:value={salaryFromMonth} disabled={!salaryText.trim()} /></label>
    <label class="field">公积金个人比例（%） <input type="text" inputmode="decimal" bind:value={housingText} placeholder="留空沿用或使用默认" /></label>
    <p class="caption secondary">假设月薪从生效月起替代本年后续调薪；沿用已记录的奖金、加班、请假、加减项和专项附加扣除。租金扣除使用目标城市标准。</p>
    {#if !valid}<p class="caption warning">请检查月薪、月份和 0% 至 100% 的公积金比例。</p>{/if}
    <button class="primary" onclick={compare} disabled={!valid || loading}>{loading ? "正在计算…" : "比较方案"}</button>
    {#if error}<p class="caption warning" role="alert">{error}</p>{/if}
    {#if result}
      <div class="table-wrap">
        <table>
          <thead><tr><th>项目</th><th>当前</th><th>假设</th><th>差额</th></tr></thead>
          <tbody>
            {#each rows as [key, label]}
              <tr><th>{label}</th><td>{formatMoney(result.current[key])}</td><td>{formatMoney(result.hypothetical[key])}</td><td>{difference(result.current[key], result.hypothetical[key])}</td></tr>
            {/each}
          </tbody>
        </table>
      </div>
      {#if result.leaveHolidayEstimateAffectsTax}<p class="caption warning">部分请假扣款因节假日未收录而估算，对比中的个税也受影响。</p>{/if}
      <p class="caption secondary">单位：元；差额 = 假设方案 − 当前方案。结果以工资条和个人所得税 App 为准。</p>
    {/if}
  {/if}
</section>

<style>
  .what-if { display: flex; flex-direction: column; gap: 8px; }
  .what-if > button { align-self: flex-start; }
  input { width: 180px; }
  .table-wrap { overflow-x: auto; }
  table { width: 100%; border-collapse: collapse; }
  th, td { padding: 6px; text-align: right; white-space: nowrap; }
  th:first-child { text-align: left; }
</style>
