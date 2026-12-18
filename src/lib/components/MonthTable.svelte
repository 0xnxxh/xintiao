<script lang="ts">
  // 逐月工资明细。金额以「分」为单位的整数相加，不经过浮点数。
  import { formatMoney, formatPercent, HIDDEN } from "$lib/format";
  import type { Snippet } from "svelte";
  import type { MonthResult } from "$lib/types";

  let { months, blurred, onselect, selected, detail }: {
    months: (MonthResult | null)[]; blurred: boolean; onselect: (month: number) => void;
    selected: number | null; detail: Snippet<[MonthResult]>;
  } = $props();

  const toFen = (value: string) => BigInt(value.replace(".", ""));
  const fromFen = (fen: bigint) => {
    const digits = (fen < 0n ? -fen : fen).toString().padStart(3, "0");
    return `${fen < 0n ? "-" : ""}${digits.slice(0, -2)}.${digits.slice(-2)}`;
  };
  const totalTax = (m: MonthResult) => fromFen(toFen(m.tax.tax) + toFen(m.separateBonusTax) + toFen(m.equityTax));
  const show = (value: string) => (blurred ? HIDDEN : formatMoney(value));

  const employed = $derived(months.filter((m): m is MonthResult => m !== null));
  const sum = (pick: (m: MonthResult) => string) =>
    fromFen(employed.reduce((total, m) => total + toFen(pick(m)), 0n));
</script>

<table class="digits">
  <thead>
    <tr>
      <th scope="col">月份</th>
      <th scope="col">税前收入</th>
      <th scope="col">个人五险一金</th>
      <th scope="col">个税</th>
      <th scope="col">预扣率</th>
      <th scope="col">到手现金</th>
      <th scope="col">公积金入账</th>
    </tr>
  </thead>
  <tbody>
    {#each months as month, index (index)}
      <tr class:selectable={!!month && !blurred} class:expanded={selected === index + 1}>
        <th scope="row">{#if month && !blurred}<button class="month" aria-expanded={selected === index + 1} onclick={() => onselect(index + 1)} aria-label={`${selected === index + 1 ? "收起" : "展开"} ${index + 1} 月工资明细`}><span class="chevron" aria-hidden="true">{selected === index + 1 ? "▾" : "▸"}</span>{index + 1} 月</button>{:else}{index + 1} 月{/if}</th>
        {#if month}
          <td>{show(month.gross)}</td>
          <td>{show(month.employeeInsurance)}</td>
          <td>{show(totalTax(month))}</td>
          <td class:jumped={!blurred && month.bracketJumped} title={!blurred && month.bracketJumped ? "本月预扣率高于上月" : undefined}>
            {blurred ? HIDDEN : `${formatPercent(month.tax.rate)}${month.bracketJumped ? " ↑" : ""}`}
          </td>
          <td class="net">{show(month.netCash)}</td>
          <td>{show(month.housingFundDeposit)}</td>
        {:else}
          <td colspan="6" class="secondary">入职前</td>
        {/if}
      </tr>
      {#if month && selected === index + 1}
        <tr class="details"><td colspan="7">{@render detail(month)}</td></tr>
      {/if}
    {/each}
  </tbody>
  <tfoot>
    <tr>
      <th scope="row">全年</th>
      <td>{show(sum((m) => m.gross))}</td>
      <td>{show(sum((m) => m.employeeInsurance))}</td>
      <td>{show(sum(totalTax))}</td>
      <td></td>
      <td class="net">{show(sum((m) => m.netCash))}</td>
      <td>{show(sum((m) => m.housingFundDeposit))}</td>
    </tr>
  </tfoot>
</table>

<style>
  table {
    width: 100%;
    border-collapse: collapse;
  }

  th,
  td {
    padding: 7px 10px;
    text-align: right;
    border-bottom: 1px solid var(--border);
    font-weight: 400;
  }

  thead th {
    color: var(--text-secondary);
    font-size: 11.5px;
  }

  th[scope="row"],
  thead th:first-child {
    text-align: left;
  }

  td[colspan] {
    text-align: center;
  }

  .net {
    font-weight: 600;
  }

  .jumped {
    color: var(--income);
  }

  tr.selectable { position: relative; cursor: pointer; }
  tr.selectable:hover, tr.expanded { background: var(--brand-soft); }
  .month { padding: 5px 0; border: 0; background: transparent; white-space: nowrap; font-weight: 600; }
  .month::after { content: ""; position: absolute; inset: 0; }
  .chevron { display: inline-block; width: 16px; color: var(--brand); font-size: 15px; }
  .details td { text-align: left; padding: 10px 0; }

  tfoot th,
  tfoot td {
    border-bottom: none;
    font-weight: 600;
  }
</style>
