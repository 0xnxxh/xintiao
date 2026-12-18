<script lang="ts">
  import { composition, perHundred } from "$lib/payroll-flow";
  import { formatMoney } from "$lib/format";
  import type { PayrollFlow } from "$lib/types";

  let { flow, canShowComposition, period }: { flow: PayrollFlow; canShowComposition: boolean; period: string } = $props();
  type Key = "netCash" | "employeeInsurance" | "tax" | "employerInsurance" | "otherNetDeduction";
  const categories: { key: Key; name: string; color: string }[] = [
    { key: "netCash", name: "到手现金", color: "var(--chart-net)" },
    { key: "employeeInsurance", name: "个人缴纳", color: "var(--chart-employee)" },
    { key: "tax", name: "预扣个税", color: "var(--chart-tax)" },
    { key: "employerInsurance", name: "单位缴纳", color: "var(--chart-employer)" },
    { key: "otherNetDeduction", name: "其他净扣", color: "var(--chart-other)" },
  ];
  let selected = $state<Key>("netCash");
  const rows = $derived(canShowComposition ? composition(flow) : null);
  const active = $derived(categories.find((item) => item.key === selected)!);
  const per = $derived(perHundred(flow[selected], flow.employerCost));
</script>

<section class="flow" aria-label={`${period}工资去向`}>
  <div class="topline"><strong>{period}工资去向</strong><span class="caption secondary">公司估算成本 ¥ {formatMoney(flow.employerCost)}</span></div>
  <div class="readout digits" aria-live="polite">
    <span class="caption secondary">{active.name}</span>
    <strong>¥ {formatMoney(flow[selected])}</strong>
    <span class="caption secondary">{per === null ? "无法计算占比" : `每百元 ${per} 元`}</span>
  </div>
  {#if rows}
    <div class="meter" role="group" aria-label="工资去向构成">
      {#each rows as row (row.key)}
        {#if row.fraction > 0}
          <button type="button" class:selected={selected === row.key} style:flex-grow={row.fraction} style:--segment={categories.find((item) => item.key === row.key)?.color}
            aria-label={`${row.name}，${formatMoney(row.amount)} 元`} aria-pressed={selected === row.key}
            onmouseenter={() => (selected = row.key)} onfocus={() => (selected = row.key)} onclick={() => (selected = row.key)}></button>
        {/if}
      {/each}
    </div>
  {:else}
    <p class="caption warning">存在负数或公司成本不大于零，无法按比例显示；下方保留各项金额。</p>
  {/if}
  <div class="keys" role="group" aria-label="查看工资去向项目">
    {#each categories as item (item.key)}
      <button type="button" class:current={selected === item.key} aria-pressed={selected === item.key}
        onmouseenter={() => (selected = item.key)} onfocus={() => (selected = item.key)} onclick={() => (selected = item.key)}>
        <i style:background={item.color}></i>{item.name}
      </button>
    {/each}
  </div>
  <details>
    <summary>计算说明</summary>
    <p class="caption secondary">公司估算成本 = 税前收入 + 单位缴纳，不含税后加项等其他单位支出，不代表实际总成本。每百元以公司估算成本为分母；四舍五入后合计可能不等于 100 元。个人和单位缴纳包含五险一金及企业年金。其他净扣含税前及税后扣项、税后加项、不计税补贴和 ESPP 缴款及退款；负数表示净增加到手。公积金和养老缴费不是消失的收入，金额不是实际到账或账户记录。</p>
  </details>
</section>

<style>
  .flow { display: flex; flex-direction: column; gap: 12px; padding: 16px; border-radius: 12px; background: var(--accent-bg); }
  .topline { display: flex; flex-wrap: wrap; justify-content: space-between; gap: 4px 12px; }
  .readout { display: flex; align-items: baseline; flex-wrap: wrap; gap: 4px 8px; min-height: 32px; }
  .readout strong { font-size: 24px; }
  .meter { display: flex; gap: 3px; height: 34px; }
  .meter button { min-width: 4px; flex-basis: 0; padding: 0; border: 0; border-radius: 4px; background: var(--segment); opacity: .7; }
  .meter button.selected { opacity: 1; }
  .keys { display: flex; flex-wrap: wrap; gap: 6px; }
  .keys button { display: inline-flex; align-items: center; gap: 5px; padding: 4px 8px; border-color: transparent; background: var(--card-bg); color: var(--text-secondary); font-size: 11.5px; }
  .keys button.current { color: var(--text); border-color: var(--brand); }
  .keys i { width: 8px; height: 8px; border-radius: 2px; }
  details > p { margin-top: 6px; }
  summary { cursor: pointer; color: var(--text-secondary); font-size: 11.5px; }
</style>
