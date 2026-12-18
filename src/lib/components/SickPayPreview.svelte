<script lang="ts">
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { formatMoney, formatPercent } from "$lib/format";
  import type { SickPreview } from "$lib/types";

  let { preview }: { preview: SickPreview } = $props();
  let linkError = $state("");

  async function openSource(url: string) {
    try {
      await openUrl(url);
      linkError = "";
    } catch (error) {
      linkError = `无法打开政策来源：${error}`;
    }
  }
</script>

<div class="preview">
  <h3>病假日期预览</h3>
  <p class="caption secondary">将记录 {preview.days.length} 天，跳过 {preview.skippedDates.length} 天。月工资比较四舍五入到分，仅供参考；政策及单位规则可能不同。</p>
  <ul>
    {#each preview.days as day (day.date)}
      <li>
        {day.date} · 支付 {formatPercent(day.paymentRate)}
        {#if day.guidance}
          · 月薪 × 比例 ¥ {formatMoney(day.estimatedMonthlyPay)} {day.guidance.belowFloor ? "低于" : "不低于"}参考下限 ¥ {formatMoney(day.guidance.monthlyFloor)}
          {#if day.floorAboveSalary}<strong>（下限高于月薪，无法仅通过减少扣款达到）</strong>{/if}
          {#if day.guidance.source.url}
            <button class="source" type="button" onclick={() => openSource(day.guidance!.source.url)}>
              最低工资 ¥ {formatMoney(day.guidance.minimumWage.amount)} · {day.guidance.minimumWage.effectiveFrom} 起 · {day.guidance.source.title}（核对于 {day.guidance.source.checkedOn}）
            </button>
          {:else}
            <span>最低工资 ¥ {formatMoney(day.guidance.minimumWage.amount)} · {day.guidance.source.title}</span>
          {/if}
        {:else}
          · 缺少适用的最低工资数据
        {/if}
      </li>
    {/each}
  </ul>
  {#if preview.missingHolidayYears.length}
    <p class="caption warning">{preview.missingHolidayYears.join("、")} 年节假日未收录，相关计算按工作制估算。</p>
  {/if}
  {#if linkError}<p class="caption warning" role="alert">{linkError}</p>{/if}
</div>

<style>
  .preview { border: 1px solid var(--border); border-radius: 8px; padding: 10px; }
  .preview h3 { margin: 0 0 6px; }
  ul { max-height: 180px; overflow: auto; padding-left: 20px; }
  li { margin: 6px 0; }
  .source { display: block; text-align: left; font-size: 0.8rem; }
</style>
