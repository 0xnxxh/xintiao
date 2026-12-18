<script lang="ts">
  import { formatMoney } from "$lib/format";
  import type { AnnualBillView } from "$lib/types";
  import PayrollFlow from "./PayrollFlow.svelte";

  let { year, result, blurred }: { year: number; result: AnnualBillView; blurred: boolean } = $props();
</script>

<section class="card annual">
  <h2>{year} 年度账单</h2>
  {#if blurred}
    <p class="secondary">金额已隐藏。</p>
  {:else}
    <p class="caption secondary">本单位预计 · {result.bill.employmentMonths} 个月。包含已记录的奖金、加班、请假、补贴及其他加减项，不代表实际工资或年度汇算结果。</p>
    <div class="figures digits">
      <div><span>税前收入</span><strong>¥ {formatMoney(result.bill.gross)}</strong></div>
      <div><span>预扣个税</span><strong>¥ {formatMoney(result.bill.tax)}</strong></div>
      <div><span>到手现金</span><strong>¥ {formatMoney(result.bill.netCash)}</strong></div>
      <div><span>公积金入账（个人及单位）</span><strong>¥ {formatMoney(result.bill.housingFundDeposit)}</strong></div>
      <div><span>个人养老缴费</span><strong>¥ {formatMoney(result.bill.pensionEmployee)}</strong></div>
      <div><span>预计个税占税前收入</span><strong>{result.bill.taxRatePercent === null ? "不可计算" : `${result.bill.taxRatePercent}%`}</strong></div>
    </div>
    <PayrollFlow flow={result.flow} canShowComposition={result.canShowComposition} period="全年" />
    {#if result.equityMissingValue}<p class="caption warning">部分股权归属未填写计税价值，个税和到手估算未包含这些批次的影响。</p>{/if}
    {#if result.tripHolidayEstimate}<p class="caption warning">节假日未收录，出差补贴无法排除未知的节假日休息日期，收入和个税可能偏差。</p>{/if}
    {#if result.leaveHolidayEstimate}<p class="caption warning">部分请假扣款因节假日未收录而估算，收入和个税可能受影响。</p>{/if}
    {#if result.hasEspp}<p class="caption secondary">到手现金已扣除 ESPP 缴款并计入余款退回；个税含折扣收益的影响，不含购入股票市值。</p>{/if}
    <p class="caption secondary">个税占比 = 预计预扣个税 ÷ 税前收入，含奖金和股权个税，分母不含股票价值；税前收入不大于零时不计算。养老缴费不是个人账户余额；请以工资条、账户记录和个人所得税 App 为准。</p>
  {/if}
</section>

<style>
  .annual { display: flex; flex-direction: column; gap: 12px; }
  .figures { display: grid; grid-template-columns: repeat(auto-fit, minmax(180px, 1fr)); gap: 12px; }
  .figures div { display: flex; flex-direction: column; gap: 4px; }
  .figures span { color: var(--text-secondary); font-size: 12px; }
</style>
