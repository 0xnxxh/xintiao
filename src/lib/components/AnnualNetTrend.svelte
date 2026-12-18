<script lang="ts">
  import { trendGeometry } from "$lib/annual-trend";
  import { formatMoney } from "$lib/format";
  import type { AnnualNetTrend } from "$lib/types";

  let { months, blurred, onselect }: { months: (AnnualNetTrend | null)[]; blurred: boolean; onselect: (month: number) => void } = $props();
  let activeMonth = $state<number | null>(null);
  const graph = $derived(trendGeometry(months, blurred));
  const active = $derived(activeMonth === null ? null : months[activeMonth - 1]);

  function description(month: AnnualNetTrend | null, number: number): string {
    if (!month) return `${number} 月无工资推演`;
    if (blurred) return `${number} 月，金额已隐藏，查看工资条`;
    let text = `${number} 月预计到手 ${formatMoney(month.netCash)} 元`;
    if (month.bonusIncrement !== null) {
      text += `，本月奖金到手增量 ${formatMoney(month.bonusIncrement)} 元`;
      if (Number(month.bonusIncrement) < 0 || Number(month.nonBonusCash) < 0) text += "，不适合分段显示";
    }
    return `${text}${month.bracketJumped ? "，预扣率上升" : ""}，查看工资条`;
  }
</script>

<section class="card trend">
  <div class="heading">
    <h2>全年预计到手</h2>
    <span class="caption secondary">选择月份查看工资条</span>
  </div>
  <div class="readout digits" aria-hidden="true">
    {#if blurred}
      <span class="secondary">金额和图形比例已隐藏</span>
    {:else if active}
      <span class="caption secondary">{active.month} 月预计到手{active.bracketJumped ? " · 预扣率上升" : ""}</span>
      <strong>¥ {formatMoney(active.netCash)}</strong>
      {#if active.bonusIncrement !== null}<span class="caption secondary">奖金到手增量 ¥ {formatMoney(active.bonusIncrement)}</span>{/if}
    {:else}
      <span class="secondary">指向或聚焦月份查看金额</span>
    {/if}
  </div>
  <div class="chart">
    <div class="zero" style:top={`${graph.zero * 1.5}px`} aria-hidden="true"></div>
    {#each months as month, index (index)}
      {@const bar = graph.bars[index]}
      <button class="month" disabled={!month} aria-label={description(month, index + 1)}
        onmouseenter={() => (activeMonth = index + 1)} onmouseleave={() => (activeMonth = null)}
        onfocus={() => (activeMonth = index + 1)} onblur={() => (activeMonth = null)}
        onclick={() => onselect(index + 1)}>
        <span class="plot" aria-hidden="true">
          {#if month && bar}
            <span class="bar" class:masked={blurred} style:top={`${bar.top}%`} style:height={`max(${bar.height}%, 1px)`}>
              {#if !blurred && bar.bonusHeight > 0}<span class="bonus" style:height={`${bar.height > 0 ? bar.bonusHeight / bar.height * 100 : 0}%`}></span>{/if}
            </span>
          {/if}
        </span>
        <span class="month-label">{index + 1}月{#if !blurred && month?.bracketJumped}<span class="jump">▲</span>{/if}</span>
      </button>
    {/each}
  </div>
  <div class="legend caption secondary"><span><i class="base"></i>非奖金到手 / 总到手</span><span><i class="bonus-key"></i>本月奖金到手增量</span><span>▲ 预扣率上升</span></div>
  <p class="caption secondary">含未来月份的估算，不代表实际到账；奖金增量不包含对后续月份预扣税的影响。</p>
</section>

<style>
  .trend { display: flex; flex-direction: column; gap: 12px; }
  .heading { display: flex; flex-wrap: wrap; align-items: baseline; justify-content: space-between; gap: 6px; }
  .readout { display: flex; flex-wrap: wrap; align-items: baseline; gap: 4px 10px; min-height: 34px; }
  .readout strong { font-size: 24px; }
  .chart { display: flex; position: relative; gap: 4px; }
  .zero { position: absolute; left: 0; right: 0; height: 1px; background: var(--border); }
  .month { position: relative; flex: 1; min-width: 0; padding: 0; border: 0; background: transparent; display: flex; flex-direction: column; align-items: center; }
  .month:hover:not(:disabled) .bar, .month:focus-visible .bar { outline: 2px solid var(--text); outline-offset: 3px; }
  .plot { position: relative; width: 100%; height: 150px; }
  .bar { display: block; position: absolute; left: 50%; width: min(28px, 70%); transform: translateX(-50%); background: var(--brand); border-radius: 4px; overflow: hidden; transition: outline-color .15s, opacity .15s; }
  .bar.masked { background: var(--border); }
  .bonus { display: block; width: 100%; background: var(--income); border-bottom: 2px solid var(--card-bg); }
  .jump { color: var(--income); font-size: 8px; }
  .month-label { padding-top: 6px; font-size: 11px; color: var(--text-secondary); }
  .legend { display: flex; flex-wrap: wrap; gap: 8px 16px; }
  .legend i { display: inline-block; width: 10px; height: 10px; border-radius: 2px; margin-right: 5px; background: var(--brand); }
  .legend .bonus-key { background: var(--income); }
</style>
