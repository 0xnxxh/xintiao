<script lang="ts">
  import { payslipDetail, reconcilePayslip } from "$lib/api";
  import { formatMoney, formatPercent } from "$lib/format";
  import { formatBaseRange } from "$lib/insurance-range";
  import type { MonthResult, PayslipDetail, PayslipReconciliation, UserProfile } from "$lib/types";
  import PayrollFlow from "./PayrollFlow.svelte";
  import Modal from "./Modal.svelte";
  import { payslipBreakdown } from "$lib/payslip-breakdown";
  import { formatHours } from "$lib/calendar-ux";

  let { year, month, profile, blurred, onclose }: {
    year: number; month: MonthResult; profile: UserProfile; blurred: boolean; onclose: () => void;
  } = $props();
  let detail = $state<{ key: string; value: PayslipDetail } | null>(null);
  let detailError = $state("");
  let loading = $state(false);
  let actual = $state("");
  let comparing = $state(false);
  let comparison = $state<{ key: string; value: PayslipReconciliation } | null>(null);
  let comparisonFailure = $state<{ key: string; message: string } | null>(null);
  let actionNotice = $state("");
  let actionError = $state("");
  let showCalculation = $state(false);
  const detailKey = $derived(JSON.stringify([year, month.month, profile, blurred]));
  const detailValue = $derived(detail?.key === detailKey ? detail.value : null);
  const comparisonKey = $derived(JSON.stringify([detailKey, actual]));
  const result = $derived(comparison?.key === comparisonKey ? comparison.value : null);
  const comparisonError = $derived(comparisonFailure?.key === comparisonKey ? comparisonFailure.message : "");
  const actualInput = $derived(actual.replaceAll(",", "").trim());
  const validActual = $derived(/^-?\d+(\.\d{1,2})?$/.test(actualInput));
  const overtimeLabels = { weekday: "工作日", restDay: "休息日", statutoryHoliday: "法定假日" };

  $effect(() => {
    const key = detailKey;
    const [selectedYear, selectedMonth, expected, hidden] = JSON.parse(key) as [number, number, UserProfile, boolean];
    let cancelled = false;
    detail = null;
    detailError = "";
    comparison = null;
    comparisonFailure = null;
    actionNotice = "";
    actionError = "";
    if (hidden) { loading = false; return; }
    loading = true;
    payslipDetail(selectedYear, selectedMonth, expected).then((value) => {
      if (!cancelled) detail = { key, value };
    }).catch((error) => {
      if (!cancelled) detailError = `读取工资明细失败：${error}`;
    }).finally(() => {
      if (!cancelled) loading = false;
    });
    return () => { cancelled = true; };
  });

  function subtract(first: string, second: string): string {
    const amount = BigInt(first.replace(".", "")) - BigInt(second.replace(".", ""));
    const absolute = amount < 0n ? -amount : amount;
    return `${amount < 0n ? "-" : ""}${absolute / 100n}.${(absolute % 100n).toString().padStart(2, "0")}`;
  }

  async function copy() {
    if (!detailValue || blurred) return;
    actionNotice = "";
    actionError = "";
    try {
      if (!navigator.clipboard?.writeText) throw new Error("当前环境不支持写入剪贴板");
      await navigator.clipboard.writeText(detailValue.text);
      actionNotice = "已复制工资条。";
    } catch (error) { actionError = `无法复制工资条：${error}`; }
  }

  async function compare() {
    if (!validActual || comparing || blurred) return;
    const key = comparisonKey;
    const [selectedYear, selectedMonth, expected] = JSON.parse(detailKey) as [number, number, UserProfile, boolean];
    comparing = true;
    comparison = null;
    comparisonFailure = null;
    try {
      const value = await reconcilePayslip(selectedYear, selectedMonth, expected, actualInput);
      if (key === comparisonKey) comparison = { key, value };
    } catch (error) {
      if (key === comparisonKey) comparisonFailure = { key, message: String(error) };
    } finally { comparing = false; }
  }
</script>

<section class="card payslip">
  <div class="heading"><h2>{year} 年 {month.month} 月工资明细</h2><button onclick={onclose}>关闭明细</button></div>
  {#if blurred}
    <p class="secondary">金额已隐藏，恢复显示后可查看工资明细。</p>
  {:else}
    {#if loading}<p class="secondary">正在读取工资明细…</p>{/if}
    {#if detailError}<p class="warning" role="alert">{detailError}</p>{/if}
    {#if detailValue}
      <button onclick={copy}>复制工资条</button>
      {#if actionNotice}<p class="caption" role="status">{actionNotice}</p>{/if}
      {#if actionError}<p class="caption warning" role="alert">{actionError}</p>{/if}
      <PayrollFlow flow={detailValue.flow} canShowComposition={detailValue.canShowComposition} period="本月" />
      <button onclick={() => (showCalculation = true)}>计算依据与核对</button>
      {#if showCalculation}
      <Modal label="计算依据与核对" onclose={() => (showCalculation = false)}>
      <div class="calculation">
      <h3>收入与到手</h3>
      <p class="caption secondary">税前收入 = 月薪 + 税前加项 + 计税补贴 + 奖金 − 请假扣款。月薪 ¥ {formatMoney(month.baseSalary)}，本月税前收入 ¥ {formatMoney(month.gross)}。</p>
      <p class="caption secondary">到手现金 = 税前收入 − 个人五险一金 − 个税 − 税前扣除项 + 税后加项和不计税补贴 − 税后扣项 − ESPP 缴款 + ESPP 余款退回。本月到手现金 ¥ {formatMoney(month.netCash)}。</p>
      {#if detailValue.overtime.length}
        <h3>加班费</h3>
        {#each detailValue.overtime as item (item.entry.id)}
          <div class="contribution">
            <strong>{item.entry.date} · {overtimeLabels[item.entry.kind]} · ¥ {formatMoney(item.fee)}</strong>
            <span>实际 {formatHours(item.entry.minutes)} 小时，计费 {formatHours(item.paidMinutes)} 小时 · 基数 ¥ {formatMoney(item.base)} ÷ 174 × {item.multiplier} 倍。</span>
            <span>计费时长按 {formatHours(item.unitMinutes)} 小时向下取整，金额按分四舍五入；工作日门槛 {formatHours(item.weekdayThresholdMinutes)} 小时。</span>
            <span>日封顶 {item.dailyCapMinutes === null ? "不限" : `${formatHours(item.dailyCapMinutes)} 小时`} · 月封顶 {item.monthlyCapMinutes === null ? "不限" : `${formatHours(item.monthlyCapMinutes)} 小时`} · 本次月剩余 {item.monthlyRemainingMinutes === null ? "不限" : `${formatHours(item.monthlyRemainingMinutes)} 小时`} · {item.entry.isCompensated ? "调休不计费" : item.entry.paidNextMonth ? "次月发放" : "当月发放"}。</span>
          </div>
        {/each}
      {/if}
      <h3>个人和单位缴纳</h3>
      {#each month.contributions as line (line.itemId)}
        <div class="contribution">
          <strong>{line.name}</strong>
          <span>基数 ¥ {formatMoney(line.base)}{line.baseClamped ? `（申报 ¥ ${formatMoney(line.declaredBase)}，按参考范围截断）` : ""} · 参考：{formatBaseRange(line.baseMin, line.baseMax, line.noBaseClamp)}</span>
          {#if line.employerBase !== line.base || line.employerDeclaredBase !== line.declaredBase || line.employerBaseMin !== line.baseMin || line.employerBaseMax !== line.baseMax}
            <span>单位基数 ¥ {formatMoney(line.employerBase)}（申报 ¥ {formatMoney(line.employerDeclaredBase)}，{formatBaseRange(line.employerBaseMin, line.employerBaseMax, line.noBaseClamp)}）。</span>
          {/if}
          <span>基数 × 比例按{line.rounding === "fen" ? "分" : line.rounding === "jiao" ? "角" : "元"}取整后加固定额：个人 {formatPercent(line.employeeRate)} + ¥ {formatMoney(line.employeeFixed)}{Number(line.employeeAnnualFixed) > 0 ? ` + 年费 ¥ ${formatMoney(line.employeeAnnualFixed)}` : ""} = ¥ {formatMoney(line.employee)}；单位 {formatPercent(line.employerRate)} + ¥ {formatMoney(line.employerFixed)}{Number(line.employerAnnualFixed) > 0 ? ` + 年费 ¥ ${formatMoney(line.employerAnnualFixed)}` : ""} = ¥ {formatMoney(line.employer)}。</span>
        </div>
      {/each}
      {#if BigInt(month.annuityEmployee.replace(".", "")) > 0n || BigInt(month.annuityEmployer.replace(".", "")) > 0n}
        <p class="caption secondary">企业年金：个人 ¥ {formatMoney(month.annuityEmployee)}；单位 ¥ {formatMoney(month.annuityEmployer)}。</p>
      {/if}
      <h3>累计预扣个税</h3>
      <p class="caption warning">社保个人缴费暂按可税前扣除估算；个人或单位超标准缴费、特殊费用的计税处理尚未覆盖，请核对实际申报。</p>
      <p class="caption secondary">公积金免税上限按个人缴费基数近似上年度月平均工资；两者不同时请核对实际申报。</p>
      <p class="caption secondary">累计应纳税所得额 = 累计收入 ¥ {formatMoney(month.tax.cumulativeIncome)} − 减除费用 ¥ {formatMoney(month.tax.cumulativeStandardDeduction)} − 专项扣除 ¥ {formatMoney(month.tax.cumulativeExemptInsurance)} − 专项附加扣除 ¥ {formatMoney(month.tax.cumulativeSpecialAdditional)} − 其他扣除 ¥ {formatMoney(month.tax.cumulativeOtherDeductions)} = ¥ {formatMoney(month.tax.cumulativeTaxable)}。</p>
      <p class="caption secondary">累计应扣税额 ¥ {formatMoney(month.tax.cumulativeTaxDue)}；预扣率 {formatPercent(month.tax.rate)}，速算扣除数 ¥ {formatMoney(month.tax.quickDeduction)}；此前已预扣 ¥ {formatMoney(subtract(month.tax.cumulativeWithheld, month.tax.tax))}，本月工资及并入奖金预扣 ¥ {formatMoney(month.tax.tax)}。</p>
      {#if BigInt(month.separateBonusTax.replace(".", "")) > 0n}<p class="caption secondary">奖金单独计税 ¥ {formatMoney(month.separateBonusTax)}。</p>{/if}
      {#if BigInt(month.equityTax.replace(".", "")) > 0n}<p class="caption secondary">股权激励单独计税 ¥ {formatMoney(month.equityTax)}。</p>{/if}
      <p class="caption secondary">本月个税合计 ¥ {formatMoney(detailValue.flow.tax)}。</p>
      {#if month.leaveHolidayEstimateAffectsTax}<p class="caption warning">累计个税受节假日未收录月份的请假估算影响。</p>{/if}
      {#if BigInt(month.housingFundTaxable.replace(".", "")) > 0n}
        <p class="caption secondary">公积金个人缴存超出免税上限、需计税的部分：¥ {formatMoney(month.housingFundTaxable)}。</p>
      {/if}
      {#if BigInt(month.housingFundEmployerTaxable.replace(".", "")) > 0n}
        <p class="caption secondary">单位公积金超出免税上限 ¥ {formatMoney(month.housingFundEmployerTaxable)}，作为非现金收入计税。</p>
      {/if}
      {#each payslipBreakdown(month) as section (section.title)}
        <h3>{section.title}</h3>
        {#each section.items as item, index (`${section.title}-${index}`)}
          <div class="contribution">
            <strong>{item.label}{item.amount === null ? "" : ` · ¥ ${formatMoney(item.amount)}`}</strong>
            <span>{item.formula}</span>
            <span>{item.note}</span>
          </div>
        {/each}
      {/each}
      <details><summary>完整工资条（估算）</summary><pre>{detailValue.text}</pre></details>
      <h3>核对工资条实发</h3>
      <p class="caption secondary">实发金额只用于本次核对，不保存。差额为实发减预计，不能单独说明差异原因。</p>
      <label class="field">工资条实发金额（元） <input type="text" inputmode="decimal" bind:value={actual} oninput={() => { comparison = null; comparisonFailure = null; }} placeholder="可输入负数或零" /></label>
      <button onclick={compare} disabled={!validActual || comparing}>{comparing ? "正在核对…" : "核对实发"}</button>
      {#if actual && !validActual}<p class="caption warning">请输入金额，最多两位小数；负数以减号开头。</p>{/if}
      {#if comparisonError}<p class="caption warning" role="alert">{comparisonError}</p>{/if}
      {#if result}
        <p>预计到手 ¥ {formatMoney(result.estimated)} · 工资条实发 ¥ {formatMoney(result.actual)} · 差额 ¥ {formatMoney(result.difference)}</p>
        <p class="caption secondary">{BigInt(result.difference.replace(".", "")) === 0n ? "金额一致；这不代表各项计算均已核实。" : "可逐项核对月薪、奖金、请假、缴费基数与比例、累计预扣、专项附加扣除、补贴及其他加减项；这些项目不代表已确认差额原因。"}</p>
      {/if}
      </div>
      </Modal>
      {/if}
    {/if}
  {/if}
</section>

<style>
  .payslip { display: flex; flex-direction: column; gap: 10px; }
  .payslip > button { align-self: flex-start; }
  .heading { display: flex; justify-content: space-between; align-items: center; gap: 8px; }
  .contribution { display: flex; flex-direction: column; gap: 3px; font-size: 0.85rem; }
  .calculation { display: flex; flex-direction: column; gap: 10px; }
  .contribution span { color: var(--text-secondary); }
  summary { cursor: pointer; font-weight: 600; }
  pre { white-space: pre-wrap; overflow-wrap: anywhere; font: inherit; }
  input { width: 180px; }
</style>
