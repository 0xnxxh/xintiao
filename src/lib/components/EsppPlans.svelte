<script lang="ts">
  import { focusHandoff } from "$lib/focus";
  import { app } from "$lib/app.svelte";
  import ConfirmAction from "$lib/components/ConfirmAction.svelte";
  import { formatMoney, formatPercent, parsePercentRate, rateToPercent } from "$lib/format";
  import type { EsppPlan, EsppPurchase, MonthResult, UserProfile } from "$lib/types";

  let { profile, year, today, months }: { profile: UserProfile; year: number; today: string; months: (MonthResult | null)[] } = $props();
  let editing = $state(false);
  let original = $state<EsppPlan | null>(null);
  let expected = $state<EsppPlan[] | null>(null);
  let name = $state("");
  let market = $state<EsppPlan["market"]>("manual");
  let currency = $state<EsppPlan["currency"]>("CNY");
  let code = $state("");
  let contribution = $state("10");
  let discount = $state("15");
  let lookback = $state(true);
  let startYear = $state(1);
  let startMonth = $state(1);
  let periodMonths = $state(6);
  let wholeShares = $state(true);
  let taxMethod = $state<EsppPlan["taxMethod"]>("integrated");
  let confirmed = $state(false);
  let reinterpret = $state(false);
  let price = $state("");
  let fxRate = $state("");
  let saving = $state(false);
  let notice = $state("");
  let error = $state("");
  let priceTarget = $state<{ plan: EsppPlan; year: number; month: number; expected: EsppPlan[] | null } | null>(null);
  let offering = $state("");
  let purchasePrice = $state("");
  let purchaseFx = $state("");
  const markets: Record<EsppPlan["market"], string> = { us: "美股", hk: "港股", shanghai: "沪市 A 股", shenzhen: "深市 A 股", manual: "手动估值" };
  const summary = $derived(app.view?.esppSummary ?? null);
  const listed = $derived((profile.esppPlans ?? []).some((plan) => plan.market !== "manual"));

  function decimal(text: string): string | null {
    const value = text.trim();
    return /^\d+(\.\d{1,28})?$/.test(value) && /[1-9]/.test(value) ? value : null;
  }

  function normalized(value: string): string {
    const [whole, fraction = ""] = value.split(".");
    const trimmed = fraction.replace(/0+$/, "");
    return `${whole.replace(/^0+(?=\d)/, "")}${trimmed ? `.${trimmed}` : ""}`;
  }

  function periodMonth(date: string): string {
    const [yearText, monthText] = date.split("-");
    return `${yearText} 年 ${Number(monthText)} 月`;
  }

  function setMarket(value: EsppPlan["market"]) {
    market = value;
    if (value === "us") currency = "USD";
    else if (value === "hk") currency = "HKD";
    else if (value !== "manual") currency = "CNY";
    reinterpret = false;
  }

  function begin(plan: EsppPlan | null) {
    expected = structuredClone($state.snapshot(profile.esppPlans ?? null));
    original = plan ? structuredClone($state.snapshot(plan)) : null;
    name = plan?.name ?? "公司 ESPP";
    market = plan?.market ?? "manual";
    currency = plan?.currency ?? "CNY";
    code = plan?.code ?? "";
    contribution = plan ? rateToPercent(plan.contributionRate) : "10";
    discount = plan ? rateToPercent(plan.discountRate) : "15";
    lookback = plan?.lookback ?? true;
    startYear = plan?.startYear ?? year;
    startMonth = plan?.startMonth ?? Number(today.slice(5, 7));
    periodMonths = plan?.periodMonths ?? 6;
    wholeShares = plan?.wholeShares ?? true;
    taxMethod = plan?.taxMethod ?? "integrated";
    confirmed = plan?.taxMethod === "separate";
    price = plan?.market === "manual" ? plan.quote?.price ?? "" : "";
    fxRate = plan?.market === "manual" ? plan.quote?.fxRate ?? "" : "";
    reinterpret = false;
    notice = "";
    error = "";
    priceTarget = null;
    editing = true;
  }

  async function savePlan() {
    if (saving || app.view?.settings.blurred) return;
    const contributionRate = parsePercentRate(contribution.trim());
    const discountRate = parsePercentRate(discount.trim());
    const parsedPrice = decimal(price);
    const parsedFx = currency === "CNY" ? "1" : decimal(fxRate);
    if (!name.trim() || Array.from(name.trim()).length > 30 || !contributionRate || !/[1-9]/.test(contributionRate)
      || !discountRate || BigInt(discount.trim().split(".")[0] || "0") >= 100n
      || !Number.isInteger(startYear) || startYear < 1 || startYear > 9999
      || !Number.isInteger(startMonth) || startMonth < 1 || startMonth > 12
      || !Number.isInteger(periodMonths) || periodMonths < 1 || periodMonths > 24) {
      error = "请检查计划名称、缴款比例、折扣和申购期；缴款比例须大于 0% 且不超过 100%，折扣须小于 100%。";
      return;
    }
    if (market === "manual" && (!parsedPrice || !parsedFx)) { error = "请填写大于 0 的每股价格和汇率。"; return; }
    if (taxMethod === "separate" && !confirmed) { error = "请先确认单位按股权激励单独计税。"; return; }
    if (original?.purchases?.length && (currency !== original.currency || market !== original.market || (market !== "manual" && code.trim().toUpperCase() !== original.code.toUpperCase())) && !reinterpret) {
      error = "更换标的或币种会按新标的解释已有实际价格，请核对并确认。";
      return;
    }
    let id: string;
    try { id = original?.id ?? crypto.randomUUID(); }
    catch { error = "无法生成计划标识，请检查系统环境。"; return; }
    const plan: EsppPlan = {
      id, name: name.trim(), market, code: market === "manual" ? "" : code.trim(), currency,
      contributionRate, discountRate, lookback, startYear, startMonth, periodMonths, wholeShares, taxMethod,
      purchases: original?.purchases,
    };
    if (market === "manual") {
      const oldQuote = original?.market === "manual" && original.currency === currency ? original.quote : undefined;
      const unchanged = oldQuote?.manual && normalized(oldQuote.price) === normalized(parsedPrice!) && normalized(oldQuote.fxRate) === normalized(parsedFx!);
      plan.quote = unchanged ? oldQuote : { price: parsedPrice!, priceDate: today, fxRate: parsedFx!, fxDate: today, manual: true };
    } else if (original?.market === market && original.currency === currency && original.code.toUpperCase() === code.trim().toUpperCase()) {
      plan.quote = original.quote;
    }
    const plans = (expected ?? []).filter((item) => item.id !== original?.id);
    plans.push(plan);
    saving = true;
    error = "";
    const saved = await app.esppChanges($state.snapshot(expected), plans, confirmed);
    saving = false;
    if (saved) { editing = false; notice = "已保存 ESPP 计划，工资估算已更新。"; }
    else { error = app.error ?? "保存 ESPP 计划失败。"; app.error = null; }
  }

  async function remove({ plan, current }: { plan: EsppPlan; current: EsppPlan[] | null }) {
    if (saving || app.view?.settings.blurred) return;
    saving = true;
    const saved = await app.esppChanges(current, (current ?? []).filter((item) => item.id !== plan.id), false);
    saving = false;
    if (saved) { editing = false; priceTarget = null; error = ""; notice = "已删除 ESPP 计划，工资估算已更新。"; }
    else { error = app.error ?? "删除 ESPP 计划失败。"; app.error = null; }
  }

  function beginPrice(plan: EsppPlan, month: number) {
    const record = plan.purchases?.find((item) => item.year === year && item.month === month);
    priceTarget = { plan: structuredClone($state.snapshot(plan)), year, month, expected: structuredClone($state.snapshot(profile.esppPlans ?? null)) };
    offering = record?.offeringPrice ?? "";
    purchasePrice = record?.purchaseDatePrice ?? "";
    purchaseFx = record?.fxRate ?? "";
    error = "";
    notice = "";
    editing = false;
  }

  async function savePrice() {
    if (!priceTarget || saving || app.view?.settings.blurred) return;
    const target = $state.snapshot(priceTarget);
    if (target.year !== year) { error = "年份已变化，请重新选择购买月份。"; return; }
    const parseOptional = (value: string) => value.trim() ? decimal(value) : undefined;
    const old = target.plan.purchases?.find((item) => item.year === year && item.month === target.month);
    const opening = target.plan.lookback ? parseOptional(offering) : old?.offeringPrice;
    const marketPrice = parseOptional(purchasePrice);
    const rate = target.plan.currency === "CNY" ? old?.fxRate : parseOptional(purchaseFx);
    if (opening === null || marketPrice === null || rate === null) { error = "实际价格和汇率须为大于 0 的数字；未知时请留空。"; return; }
    const records = (target.plan.purchases ?? []).filter((item) => item.year !== year || item.month !== target.month);
    if (opening || marketPrice || rate) records.push({ year, month: target.month, offeringPrice: opening, purchaseDatePrice: marketPrice, fxRate: rate });
    const changed = { ...target.plan, purchases: records.length ? records : undefined };
    const plans = (target.expected ?? []).map((item) => item.id === changed.id ? changed : item);
    saving = true;
    error = "";
    const saved = await app.esppChanges(target.expected, plans, false);
    saving = false;
    if (saved) { priceTarget = null; notice = "已保存实际价格，购买和个税估算已更新。"; }
    else { error = app.error ?? "保存实际价格失败。"; app.error = null; }
  }

  function purchasesFor(plan: EsppPlan): { month: number; purchase: EsppPurchase }[] {
    return months.flatMap((month) => month?.espp.filter((item) => item.plan.id === plan.id && item.purchase)
      .map((item) => ({ month: item.month, purchase: item.purchase! })) ?? []);
  }
  const handoff = focusHandoff();
</script>

<section class="card espp">
  <h2>员工股票购买计划（ESPP）</h2>
  {#if app.view?.settings.blurred}
    <p class="secondary">金额已隐藏；恢复显示后可查看和编辑 ESPP。未保存的输入会保留。</p>
  {:else}
    <p class="caption secondary">每月按月薪比例缴款，期末按折扣价购买。缴款从到手现金扣除；折扣收益不是现金，只计入个税。暂不支持中途调整比例、退出、缴款上限和余款结转。</p>
    <div class="plan">
      <div class="heading"><strong>价格与汇率</strong><button disabled={!listed || app.view?.quoteRefreshing} onclick={() => app.refreshQuotes()}>{app.view?.quoteRefreshing ? "正在获取…" : "刷新价格"}</button></div>
      <label class="field">每天自动获取一次价格和汇率 <input type="checkbox" checked={app.view?.settings.quoteAutoRefresh ?? true} disabled={!listed} onchange={(event) => app.updateSettings({ quoteAutoRefresh: event.currentTarget.checked })} /></label>
      <p class="caption secondary">联网仅向腾讯行情发送股票和汇率代码；汇率缺失时向 Frankfurter 请求币种汇率，不发送薪资。接口可能变更或限流，失败时保留旧值并提示。</p>
      {#if app.view?.quoteError}<p class="caption warning" role="alert">{app.view.quoteError}</p>{/if}
    </div>
    {#if !profile.esppPlans?.length}<p class="secondary">还没有 ESPP 计划。</p>{/if}
    {#if summary}
      <h3>{year} 年预计</h3>
      <div class="summary">
        <span>全年缴款 ¥ {formatMoney(summary.contributions)}</span><span>预计购入 {summary.shares} 股</span>
        <span>预计购买金额 ¥ {formatMoney(summary.cost)}</span><span>购入时市值 ¥ {formatMoney(summary.marketValue)}</span>
        <span>折扣收益 ¥ {formatMoney(summary.gain)}</span><span>余款退回 ¥ {formatMoney(summary.refund)}</span>
        <span>折扣收益造成的预扣个税变化 ¥ {formatMoney(summary.taxImpact)}</span>
      </div>
      {#if summary.missingPrice}<p class="caption warning">部分购买缺少价格或汇率，股数、收益和个税不含这些购买。</p>{/if}
      {#if summary.usesLatestQuote}<p class="caption secondary">部分购买按最近一次价格和汇率估算；购买后请补填实际价格。</p>{/if}
    {:else if app.view?.esppSummaryError}<p class="caption warning">{app.view.esppSummaryError}</p>{/if}
    {#each profile.esppPlans ?? [] as plan (plan.id)}
      <div class="plan">
        <div class="heading"><strong>{plan.name}</strong><span class="actions"><button disabled={saving} onclick={() => begin(plan)}>编辑</button><ConfirmAction disabled={saving} message={`删除“${plan.name}”及其实际价格？工资估算会重新计算。`} snapshot={() => ({ plan: structuredClone($state.snapshot(plan)), current: structuredClone($state.snapshot(profile.esppPlans ?? null)) })} onconfirm={remove} /></span></div>
        <p class="caption secondary">{markets[plan.market]} {plan.market === "manual" ? plan.currency : plan.code} · 缴款 {formatPercent(plan.contributionRate)} · 折扣 {formatPercent(plan.discountRate)} · 每 {plan.periodMonths} 个月一期 · {plan.wholeShares ? "整股" : "可买零股"} · {plan.taxMethod === "integrated" ? "并入工资计税" : "股权激励单独计税"}</p>
        {#if plan.quote}<p>最近价格 {plan.currency} {plan.quote.price} · {plan.quote.priceDate}{plan.currency === "CNY" ? "" : ` · 汇率 ${plan.quote.fxRate}（${plan.quote.fxDate}）`} · {plan.quote.manual ? "手动填写" : "行情"}{plan.quote.name ? ` · ${plan.quote.name}` : ""}</p>
        {:else}<p class="caption warning">缺少价格或汇率，无法估算购买；可补填实际价格。</p>{/if}
        {#if !purchasesFor(plan).length}<p class="caption secondary">{year} 年没有购买月。</p>{/if}
        {#each purchasesFor(plan) as item}
          <div class="purchase">
            <div class="heading"><strong>{item.month} 月购买 · {periodMonth(item.purchase.periodStart)} 至 {periodMonth(item.purchase.periodEnd)}</strong><button disabled={saving} onclick={() => beginPrice(plan, item.month)}>填写或修改实际价格</button></div>
            <p>本期累计缴款 ¥ {formatMoney(item.purchase.contributions)}</p>
            {#if item.purchase.estimate}
              {@const estimate = item.purchase.estimate}
              <p>{estimate.offeringPrice === null ? "" : `期初市价 ${plan.currency} ${estimate.offeringPrice} · `}购买日市价 {plan.currency} {estimate.marketPrice} · 购买价 {plan.currency} {estimate.purchasePrice} · 汇率 {estimate.fxRate}</p>
              <p>购入 {estimate.shares} 股 · 成本 ¥ {formatMoney(estimate.cost)} · 余款退回 ¥ {formatMoney(estimate.refund)} · 市值 ¥ {formatMoney(estimate.marketValue)} · 折扣收益 ¥ {formatMoney(estimate.gain)}</p>
              {#if estimate.usesLatestQuote || estimate.offeringPriceMissing}<p class="caption warning">部分价格或汇率按最近值估算，期初价缺失时回溯只按购买日市价计算。</p>{/if}
            {:else}<p class="caption warning">缺少价格或汇率：只扣缴款，未估算股数、余款和折扣收益个税。</p>{/if}
          </div>
        {/each}
      </div>
    {/each}
    {#if editing}
      <h3>{original ? "编辑 ESPP 计划" : "添加 ESPP 计划"}</h3>
      <label class="field">计划名称 <input type="text" maxlength="30" bind:value={name} {@attach handoff.enter} /></label>
      <label class="field">市场 <select value={market} onchange={(event) => setMarket(event.currentTarget.value as EsppPlan["market"])}>{#each Object.entries(markets) as [value, label]}<option {value}>{label}</option>{/each}</select></label>
      {#if market === "manual"}
        <label class="field">币种 <select bind:value={currency} onchange={() => (reinterpret = false)}><option value="CNY">人民币</option><option value="USD">美元</option><option value="HKD">港元</option></select></label>
        <label class="field">每股价格（{currency}） <input type="text" inputmode="decimal" bind:value={price} /></label>
        {#if currency !== "CNY"}<label class="field">汇率（1 {currency} 兑人民币） <input type="text" inputmode="decimal" bind:value={fxRate} /></label>{/if}
        <p class="caption secondary">手动估值不联网；价格和汇率需自行更新。</p>
      {:else}
        <label class="field">股票代码 <input type="text" bind:value={code} oninput={() => (reinterpret = false)} /></label>
        <p class="caption secondary">保存后可获取行情，购买后请按实际成交补填价格。</p>
      {/if}
      {#if original?.purchases?.length && (currency !== original.currency || market !== original.market || (market !== "manual" && code.trim().toUpperCase() !== original.code.toUpperCase()))}
        <label class="field">已核对已有实际价格将按新标的和币种解释 <input type="checkbox" bind:checked={reinterpret} /></label>
      {/if}
      <label class="field">每月缴款占月薪（%） <input type="text" inputmode="decimal" bind:value={contribution} /></label>
      <label class="field">购买折扣（%） <input type="text" inputmode="decimal" bind:value={discount} /></label>
      <label class="field">回溯定价 <input type="checkbox" bind:checked={lookback} /></label>
      <label class="field">首期开始年份 <input type="number" min="1" max="9999" bind:value={startYear} /></label>
      <label class="field">首期开始月份 <input type="number" min="1" max="12" bind:value={startMonth} /></label>
      <label class="field">每期月数 <input type="number" min="1" max="24" bind:value={periodMonths} /></label>
      <label class="field">只买整股，余款在购买月退回 <input type="checkbox" bind:checked={wholeShares} /></label>
      <label class="field">折扣收益计税方式 <select bind:value={taxMethod}><option value="integrated">并入购买当月工资</option><option value="separate">股权激励单独计税</option></select></label>
      {#if taxMethod === "separate"}<label class="field">我已向单位确认按股权激励单独计税 <input type="checkbox" bind:checked={confirmed} /></label>{/if}
      <div class="actions"><button disabled={saving} onclick={() => (editing = false)}>取消</button><button class="primary" disabled={saving} onclick={savePlan}>保存计划</button></div>
    {:else}
      <button disabled={saving} onclick={() => begin(null)} data-focus-fallback {@attach handoff.leave}>添加 ESPP 计划</button>
    {/if}
    {#if priceTarget}
      <h3>实际价格 · {priceTarget.plan.name} · {priceTarget.year} 年 {priceTarget.month} 月</h3>
      {#if priceTarget.plan.lookback}<label class="field">期初市价（{priceTarget.plan.currency}） <input type="text" inputmode="decimal" bind:value={offering} /></label>{/if}
      <label class="field">购买日市价（{priceTarget.plan.currency}） <input type="text" inputmode="decimal" bind:value={purchasePrice} /></label>
      {#if priceTarget.plan.currency !== "CNY"}<label class="field">购买日汇率 <input type="text" inputmode="decimal" bind:value={purchaseFx} /></label>{/if}
      <p class="caption secondary">以券商或单位购买确认单为准。留空时按最近价格和汇率估算；全部留空会删除该期实际价格记录。</p>
      <div class="actions"><button disabled={saving} onclick={() => (priceTarget = null)}>取消</button><button class="primary" disabled={saving} onclick={savePrice}>保存实际价格</button></div>
    {/if}
    {#if notice}<p class="caption" role="status">{notice}</p>{/if}
    {#if error}<p class="caption warning" role="alert">{error}</p>{/if}
  {/if}
</section>

<style>
  .espp { display: flex; flex-direction: column; gap: 8px; }
  .espp > button { align-self: flex-start; }
  .summary { display: grid; grid-template-columns: repeat(auto-fit, minmax(200px, 1fr)); gap: 8px; }
  .plan, .purchase { display: flex; flex-direction: column; gap: 6px; border: 1px solid var(--border); border-radius: 8px; padding: 10px; }
  .plan p { margin: 0; }
  .heading, .actions { display: flex; align-items: center; justify-content: space-between; gap: 8px; }
  .actions { justify-content: flex-end; }
  input[type="text"], input[type="number"] { width: 180px; }
</style>
