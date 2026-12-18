<script lang="ts">
  // 主窗口：首次使用时是引导，之后是逐月明细和设置。
  import { app } from "$lib/app.svelte";
  import { onMount, tick as nextFrame } from "svelte";
  import { onOpenSettings } from "$lib/api";
  import Allowances from "$lib/components/Allowances.svelte";
  import AnnualBill from "$lib/components/AnnualBill.svelte";
  import AnnualNetTrend from "$lib/components/AnnualNetTrend.svelte";
  import BasicSettings from "$lib/components/BasicSettings.svelte";
  import BackupSettings from "$lib/components/BackupSettings.svelte";
  import BackupRestore from "$lib/components/BackupRestore.svelte";
  import BonusRecords from "$lib/components/BonusRecords.svelte";
  import Calendar from "$lib/components/Calendar.svelte";
  import ClockEditor from "$lib/components/ClockEditor.svelte";
  import EmploymentStart from "$lib/components/EmploymentStart.svelte";
  import EquityGrants from "$lib/components/EquityGrants.svelte";
  import EsppPlans from "$lib/components/EsppPlans.svelte";
  import InsuranceSettings from "$lib/components/InsuranceSettings.svelte";
  import LiveAmount from "$lib/components/LiveAmount.svelte";
  import Heartbeat from "$lib/components/Heartbeat.svelte";
  import MonthTable from "$lib/components/MonthTable.svelte";
  import Modal from "$lib/components/Modal.svelte";
  import NavIcon from "$lib/components/NavIcon.svelte";
  import Payslip from "$lib/components/Payslip.svelte";
  import Onboarding from "$lib/components/Onboarding.svelte";
  import BrandMark from "$lib/components/BrandMark.svelte";
  import PayrollAdjustments from "$lib/components/PayrollAdjustments.svelte";
  import PaydayReminder from "$lib/components/PaydayReminder.svelte";
  import SalaryChanges from "$lib/components/SalaryChanges.svelte";
  import SpecialDeductions from "$lib/components/SpecialDeductions.svelte";
  import WhatIf from "$lib/components/WhatIf.svelte";
  import AppearanceSettings from "$lib/components/AppearanceSettings.svelte";
  import { basisLabels, menuBarStyleLabels, specialDeductionLabels, stateSubtitle, stateTitle } from "$lib/labels";
  import { formatMoney, HIDDEN, secondsToTime } from "$lib/format";
  import type { ClockEntry } from "$lib/types";

  const view = $derived(app.view);
  const tick = $derived(app.tick);
  type Page = "detail" | "calendar" | "bonus" | "stock" | "settings";
  const pages: { id: Page; label: string }[] = [
    { id: "detail", label: "明细" },
    { id: "calendar", label: "日历" },
    { id: "bonus", label: "奖金" },
    { id: "stock", label: "股票" },
    { id: "settings", label: "设置" },
  ];
  let tab = $state<Page>("detail");
  let prefersTopNavigation = $state(false);
  let narrowNavigation = $state(false);
  const topNavigation = $derived(prefersTopNavigation || narrowNavigation);
  let privacyBusy = $state(false);
  let showWhatIf = $state(false);
  let showAnnual = $state(false);
  let settingPage = $state<"basic" | "display" | "backup" | "insurance" | "employment" | "salary" | "deductions" | "allowances" | "adjustments" | null>(null);
  let recovery = $state<{ entry: ClockEntry; suggestedEnd: number | null } | null>(null);
  let reviewBusy = $state(false);
  let payslipMonth = $state<number | null>(null);
  let payslipTarget = $state<HTMLElement | null>(null);
  const reviewDue = $derived(!!view?.profile && view.computedYear > 0
    && (view.profile.lastAnnualReviewYear === undefined || view.profile.lastAnnualReviewYear < view.computedYear));
  const latestSalaryChange = $derived([...(view?.profile?.salaryChanges ?? [])]
    .sort((first, second) => second.year - first.year || second.month - first.month)[0]);

  function recordNames(items: { name: string }[] | undefined): string {
    if (!items?.length) return "暂无记录";
    return items.slice(0, 2).map((item) => item.name).join("、")
      + (items.length > 2 ? ` 等 ${items.length} 项` : "");
  }

  onMount(() => {
    const narrow = matchMedia("(max-width: 899px)");
    const syncNavigation = () => (narrowNavigation = narrow.matches);
    syncNavigation();
    narrow.addEventListener("change", syncNavigation);
    const stopping = onOpenSettings(() => (tab = "settings"));
    return () => {
      narrow.removeEventListener("change", syncNavigation);
      void stopping.then((stop) => stop());
    };
  });

  async function confirmReview() {
    if (!view?.profile || reviewBusy || view.settings.blurred || view.problem) return;
    reviewBusy = true;
    await app.confirmAnnualReview(view.computedYear, structuredClone($state.snapshot(view.profile)));
    reviewBusy = false;
  }

  async function openPayslip(month: number) {
    payslipMonth = month;
    await nextFrame();
    payslipTarget?.scrollIntoView({ block: "start", behavior: matchMedia("(prefers-reduced-motion: reduce)").matches ? "instant" : "smooth" });
    payslipTarget?.focus({ preventScroll: true });
  }

  function togglePayslip(month: number) {
    if (payslipMonth === month) payslipMonth = null;
    else void openPayslip(month);
  }

  async function toggleBlur() {
    if (!view || privacyBusy) return;
    privacyBusy = true;
    try { await app.updateSettings({ blurred: !view.settings.blurred }); }
    finally { privacyBusy = false; }
  }
</script>

{#if view?.isMacos}
  <div class="window-chrome" data-tauri-drag-region></div>
{/if}

{#if !view || !tick}
  <main class="center">
    {#if app.error}
      <p class="warning" role="alert">{app.error}</p>
    {:else}
      <p class="secondary">正在读取…</p>
    {/if}
  </main>
{:else if view.needsOnboarding}
  <Onboarding windowChrome={view.isMacos} />
{:else}
  {#snippet navigation()}
    {#each pages as page (page.id)}
      <button class:current={tab === page.id} aria-label={page.label} aria-current={tab === page.id ? "page" : undefined}
        onclick={() => { tab = page.id; showWhatIf = false; }}>
        <NavIcon name={page.id} /><span>{page.label}</span>
      </button>
    {/each}
  {/snippet}
  <div class="shell" class:top-preferred={topNavigation} class:macos={view.isMacos}>
    <button class="layout-button plain" aria-label={prefersTopNavigation ? "切换到侧边导航" : "切换到顶部导航"}
      title={prefersTopNavigation ? "切换到侧边导航" : "切换到顶部导航"}
      onclick={() => (prefersTopNavigation = !prefersTopNavigation)}><NavIcon name="layout" /></button>
    <div class="brand" data-tauri-drag-region="deep"><BrandMark size={30} /><strong>薪跳</strong></div>
    <aside class="sidebar" inert={topNavigation} aria-hidden={topNavigation}>
      <nav aria-label="主导航">{@render navigation()}</nav>
    </aside>
    <div class="workspace">
      <div class="top-navigation-shell" inert={!topNavigation} aria-hidden={!topNavigation}>
        <nav class="top-navigation" aria-label="主导航" data-tauri-drag-region="deep">{@render navigation()}</nav>
      </div>
  <main>
    <header class="page-header">
      <div class="page-title">
        <h1>{tab === "detail" ? "工资明细" : pages.find((page) => page.id === tab)?.label}</h1>
        {#if view.cityName}<p class="secondary">{view.cityName} · {view.computedYear} 年</p>{/if}
      </div>
      <span class="spacer"></span>
      {#if tab === "detail" && view.profile}
        <button disabled={view.settings.blurred} aria-haspopup="dialog" onclick={() => (showWhatIf = true)}>假如</button>
      {/if}
      {#if view.profile}
        <button class="privacy" disabled={privacyBusy} onclick={toggleBlur}>
          <NavIcon name={view.settings.blurred ? "eye" : "eye-off"} />
          {view.settings.blurred ? "显示金额" : "隐藏金额"}
        </button>
      {/if}
    </header>

    {#if view.problem}
      <p class="card warning" role="alert">{view.problem}</p>
      {#if !view.profile}<section class="card"><h2>从加密备份恢复</h2><BackupRestore /></section>{/if}
    {/if}
    {#if view.privacyError}<p class="card warning" role="alert">{view.privacyError}</p>{/if}
    {#if view.unlockClockMessage}
      <p class="card" class:warning={view.unlockClockMessage.isError} role={view.unlockClockMessage.isError ? "alert" : "status"}>{view.unlockClockMessage.text}</p>
    {/if}
    {#if reviewDue && view.profile}
      <section class="card">
        <h2>{view.computedYear} 年设置待核对</h2>
        <p class="caption secondary">请核对本年月薪、缴纳基数和专项附加扣除，修改后先保存。确认只标记本年，不修改设置。</p>
        {#if view.profile.startYear === undefined}
          <p class="caption warning">入职年份尚未确认，本年仍按原入职月份起算。</p>
        {/if}
        {#if tab === "settings"}
          <button onclick={confirmReview} disabled={reviewBusy || view.settings.blurred || !!view.problem}>我已核对本年设置</button>
          {#if view.settings.blurred}<p class="caption secondary">恢复显示金额后可确认。</p>{/if}
          {#if app.error}<p class="caption warning" role="alert">{app.error}</p>{/if}
        {:else}
          <button onclick={() => (tab = "settings")}>前往设置核对</button>
        {/if}
      </section>
    {/if}
    {#if tick.missedClockOut && view.profile}
      <section class="card">
        <p>{tick.missedClockOut.entry.workDate} 的打卡尚未结束，可能忘记打下班卡，也可能仍在工作。</p>
        <button onclick={() => { app.error = null; recovery = structuredClone($state.snapshot(tick.missedClockOut!)); }}>补记下班</button>
      </section>
    {/if}
    {#if recovery && view.profile}
      <ClockEditor profile={view.profile} date={recovery.entry.workDate} entry={recovery.entry} {recovery} onclose={() => (recovery = null)} />
    {/if}

    {#if tab === "detail"}
      {#if showWhatIf && view.profile}
        <Modal label="假如" onclose={() => (showWhatIf = false)}><WhatIf profile={view.profile} year={view.computedYear} /></Modal>
      {/if}
      {#if tick.dashboard}
        <section class="card today">
          <div>
            <p class="today-label">今日已赚 <span>· {basisLabels[view.settings.basis]}</span></p>
            <LiveAmount {tick} blurred={view.settings.blurred} mode={view.settings.appearance.amountMotion} font={view.settings.appearance.amountFont} />
            <p class="caption secondary digits">{stateSubtitle(tick.dashboard, view.settings.blurred)}</p>
          </div>
          <div class="today-status">
            <span class="state"><span class:beating={tick.earning && !view.settings.blurred} class="state-dot"></span>{tick.onLeave ? "请假 · " : ""}{stateTitle(tick.dashboard.snapshot.state)}</span>
            <Heartbeat active={tick.earning && !view.settings.blurred} />
          </div>
        </section>
      {/if}
      {#if view.annualBill}
        <section class="annual-summary">
          <div class="summary-heading">
            <h2>本单位年度预计</h2>
            <button disabled={view.settings.blurred} aria-haspopup="dialog" onclick={() => (showAnnual = true)}>查看年度账单</button>
          </div>
          <div class="summary-figures digits">
            <div><span>全年预计税前</span><strong>¥ {view.settings.blurred ? HIDDEN : formatMoney(view.annualBill.bill.gross)}</strong></div>
            <div><span>全年预计到手现金</span><strong>¥ {view.settings.blurred ? HIDDEN : formatMoney(view.annualBill.bill.netCash)}</strong></div>
            <div><span>全年预计个税</span><strong>¥ {view.settings.blurred ? HIDDEN : formatMoney(view.annualBill.bill.tax)}</strong></div>
          </div>
        </section>
      {/if}
      {#if view.annualTrend}
        <AnnualNetTrend months={view.annualTrend} blurred={view.settings.blurred} onselect={openPayslip} />
      {:else if view.annualTrendError}
        <p class="card warning" role="alert">无法计算全年到手趋势：{view.annualTrendError}</p>
      {/if}
      {#if view.months.length > 0}
        <section class="card">
          <div class="summary-heading">
            <h2>{view.computedYear} 年逐月工资（预计）</h2>
            <button disabled={view.settings.blurred || !view.months[Number(tick.today.slice(5, 7)) - 1]}
              onclick={() => openPayslip(Number(tick.today.slice(5, 7)))}>查看本月</button>
          </div>
          <div class="table-wrap">
            <MonthTable months={view.months} blurred={view.settings.blurred} onselect={togglePayslip} selected={payslipMonth}>
              {#snippet detail(month)}
                {#if view.profile}
                  <div class="payslip-target" tabindex="-1" bind:this={payslipTarget}>
                    <Payslip year={view.computedYear} {month} profile={view.profile} blurred={view.settings.blurred} onclose={() => (payslipMonth = null)} />
                  </div>
                {/if}
              {/snippet}
            </MonthTable>
          </div>
          {#if view.holidaysMissing}
            <p class="caption secondary">本年节假日未收录，工作日暂按周末规则推算。</p>
          {/if}
          <p class="caption secondary">估算结果以工资条和个人所得税 App 为准。</p>
        </section>
      {/if}
      {#if showAnnual && view.annualBill}
        <Modal label="年度账单" onclose={() => (showAnnual = false)}>
          <AnnualBill year={view.computedYear} result={view.annualBill} blurred={view.settings.blurred} />
        </Modal>
      {/if}
    {:else if tab === "calendar" && view.profile}
      <Calendar profile={view.profile} today={tick.today} />
    {:else if tab === "bonus" && view.profile}
      <BonusRecords profile={view.profile} year={view.computedYear} />
    {:else if tab === "stock" && view.profile}
      <EquityGrants profile={view.profile} year={view.computedYear} />
      <EsppPlans profile={view.profile} year={view.computedYear} today={tick.today} months={view.months} />
    {:else if view.profile}
      <details class="settings-group card" open>
        <summary><span><strong>薪资与工作</strong><small>{view.cityName ?? "工作城市"} · {"doubleRest" in view.profile.weekPattern ? "双休" : "singleRest" in view.profile.weekPattern ? "单休" : "bigSmallWeek" in view.profile.weekPattern ? "大小周" : "自定义工作制"} · {secondsToTime(view.profile.schedule.start)}–{secondsToTime(view.profile.schedule.end)} · 打卡{view.profile.clockRecordingEnabled ? "开启" : "关闭"}</small></span><span class="chevron" aria-hidden="true">⌄</span></summary>
        <div class="setting-grid">
          <button class="setting-item" aria-haspopup="dialog" onclick={() => (settingPage = "basic")}>
            <span><strong>基本设置</strong><small>初始月薪 {view.settings.blurred ? HIDDEN : `¥ ${formatMoney(view.profile.monthlySalary)}`} · 每月 {view.profile.payday} 日发薪</small></span><span aria-hidden="true">›</span>
          </button>
          <button class="setting-item" aria-haspopup="dialog" onclick={() => (settingPage = "insurance")}>
            <span><strong>五险一金</strong><small>{view.settings.blurred ? "基数已隐藏" : `社保 ${view.profile.socialBase ? `¥ ${formatMoney(view.profile.socialBase)}` : "按月薪"} · 公积金 ${view.profile.housingBase ? `¥ ${formatMoney(view.profile.housingBase)}` : "按月薪"}`}</small></span><span aria-hidden="true">›</span>
          </button>
          <button class="setting-item" aria-haspopup="dialog" onclick={() => (settingPage = "employment")}>
            <span><strong>入职信息</strong><small>{view.profile.startYear === undefined ? `本年 ${view.profile.startMonth} 月起算` : `${view.profile.startYear} 年 ${view.profile.startMonth} 月入职`}</small></span><span aria-hidden="true">›</span>
          </button>
        </div>
      </details>
      <details class="settings-group card">
        <summary><span><strong>收入与扣除</strong><small>调薪、专项扣除、补贴及其他项目</small></span><span class="chevron" aria-hidden="true">⌄</span></summary>
        <div class="setting-grid">
          <button class="setting-item" aria-haspopup="dialog" onclick={() => (settingPage = "salary")}>
            <span><strong>调薪记录</strong><small>{view.settings.blurred ? "金额已隐藏" : latestSalaryChange ? `最近记录：${latestSalaryChange.year} 年 ${latestSalaryChange.month} 月 · ¥ ${formatMoney(latestSalaryChange.salary)}` : "暂无记录"}</small></span><span aria-hidden="true">›</span>
          </button>
          <button class="setting-item" aria-haspopup="dialog" onclick={() => (settingPage = "deductions")}>
            <span><strong>专项附加扣除</strong><small>{view.settings.blurred ? "内容已隐藏" : recordNames(view.profile.specialDeductions.map((item) => ({ name: specialDeductionLabels[Object.keys(item.kind)[0]] })))}</small></span><span aria-hidden="true">›</span>
          </button>
          <button class="setting-item" aria-haspopup="dialog" onclick={() => (settingPage = "allowances")}>
            <span><strong>补贴</strong><small>{view.settings.blurred ? "内容已隐藏" : recordNames(view.profile.allowances)}</small></span><span aria-hidden="true">›</span>
          </button>
          <button class="setting-item" aria-haspopup="dialog" onclick={() => (settingPage = "adjustments")}>
            <span><strong>其他加减项</strong><small>{view.settings.blurred ? "内容已隐藏" : recordNames(view.profile.payrollAdjustments)}</small></span><span aria-hidden="true">›</span>
          </button>
        </div>
      </details>
      <AppearanceSettings appearance={view.settings.appearance} />
      <details class="settings-group card">
        <summary><span><strong>显示、隐私与数据</strong><small>{view.isMacos ? `菜单栏：${menuBarStyleLabels[view.settings.menuBarStyle]}` : "通知区域：产品图标"} · 发薪提醒：{view.reminderSupported ? (view.settings.paydayReminderEnabled ? "开启" : "关闭") : "不支持"}</small></span><span class="chevron" aria-hidden="true">⌄</span></summary>
        <div class="setting-grid">
          <button class="setting-item" aria-haspopup="dialog" onclick={() => (settingPage = "display")}>
            <span><strong>显示与隐私</strong><small>金额{view.settings.blurred ? "已隐藏" : "显示中"} · 捕获保护{view.captureSupported ? (view.settings.hideFromCapture ? "开启" : "关闭") : "不支持"}</small></span><span aria-hidden="true">›</span>
          </button>
          <button class="setting-item" aria-haspopup="dialog" onclick={() => (settingPage = "backup")}>
            <span><strong>加密备份</strong><small>导出或恢复档案</small></span><span aria-hidden="true">›</span>
          </button>
        </div>
        <PaydayReminder />
      </details>
      {#if settingPage}
        <Modal label={{ basic: "基本设置", display: "显示与隐私", backup: "加密备份", insurance: "五险一金", employment: "入职信息", salary: "调薪记录", deductions: "专项附加扣除", allowances: "补贴", adjustments: "其他加减项" }[settingPage]} onclose={() => (settingPage = null)}>
          {#if settingPage === "basic"}<BasicSettings profile={view.profile} section="work" />
          {:else if settingPage === "display"}<BasicSettings profile={view.profile} section="display" />
          {:else if settingPage === "backup"}<BackupSettings />
          {:else if settingPage === "insurance"}<InsuranceSettings profile={view.profile} today={tick.today} />
          {:else if settingPage === "employment"}<EmploymentStart profile={view.profile} year={view.computedYear} />
          {:else if settingPage === "salary"}<SalaryChanges profile={view.profile} year={view.computedYear} />
          {:else if settingPage === "deductions"}<SpecialDeductions profile={view.profile} />
          {:else if settingPage === "allowances"}<Allowances profile={view.profile} year={view.computedYear} />
          {:else}<PayrollAdjustments profile={view.profile} />{/if}
        </Modal>
      {/if}
    {/if}
  </main>
    </div>
  </div>
{/if}

<style>
  .window-chrome { position: fixed; top: 0; left: 0; right: 0; height: 54px; z-index: 1; background: var(--card-bg); }
  .payslip-target { scroll-margin-top: 16px; }
  .shell { position: relative; display: flex; min-height: 100vh; }
  .sidebar { position: sticky; top: 0; align-self: flex-start; height: 100vh; width: 168px; flex: none; display: flex; flex-direction: column; padding: 69px 12px 20px; overflow: hidden; background: var(--card-bg); border-right: 1px solid var(--border); transition: width 280ms ease, padding 280ms ease, border-width 280ms ease; }
  .brand { position: fixed; top: 12px; left: 58px; z-index: 3; height: 30px; display: flex; align-items: center; gap: 8px; font-size: 16px; white-space: nowrap; }
  .sidebar nav { display: flex; flex-direction: column; gap: 4px; min-width: 143px; }
  .sidebar > * { transition: opacity 180ms ease, transform 280ms ease; }
  nav button { display: flex; align-items: center; gap: 10px; border: 0; background: transparent; padding: 10px 12px; color: var(--text-secondary); text-align: left; }
  nav button.current { background: var(--accent-bg); color: var(--brand); font-weight: 650; }
  .workspace { min-width: 0; flex: 1; }
  .top-navigation-shell { position: sticky; top: 0; z-index: 2; max-height: 0; overflow: hidden; background: var(--card-bg); transition: max-height 280ms ease; }
  .top-navigation { position: relative; display: flex; align-items: center; justify-content: center; gap: 4px; height: 54px; border-bottom: 1px solid var(--border); opacity: 0; transform: translateY(-8px); transition: opacity 180ms ease, transform 280ms ease; }
  .top-navigation button { padding: 8px 12px; }
  main {
    display: flex;
    flex-direction: column;
    gap: 14px;
    max-width: 1000px;
    margin: 0 auto;
    padding: 28px 28px 36px;
  }

  main.center {
    height: 100vh;
    align-items: center;
    justify-content: center;
  }

  .page-header {
    display: flex;
    align-items: flex-start;
    gap: 12px;
    margin-bottom: 8px;
  }

  h1 { font-size: 22px; line-height: 1.3; }
  .page-title p { margin-top: 4px; font-size: 12px; }
  .layout-button { position: fixed; top: 12px; left: 16px; z-index: 3; width: 30px; height: 30px; display: grid; place-items: center; }
  .privacy { display: inline-flex; align-items: center; gap: 6px; white-space: nowrap; }

  h2 {
    font-size: 14px;
    margin-bottom: 8px;
  }

  .spacer {
    flex: 1;
  }

  .today {
    display: flex;
    justify-content: space-between;
    gap: 20px;
    align-items: center;
    padding: 22px 24px;
    background: linear-gradient(115deg, var(--accent-bg), var(--card-bg));
    border-color: color-mix(in srgb, var(--brand) 16%, var(--border));
  }
  .today-label { margin-bottom: 8px; font-size: 13px; font-weight: 650; }
  .today-label span { color: var(--text-secondary); font-weight: 400; }
  .today :global(.caption) { margin-top: 8px; }
  .today-status { display: flex; flex-direction: column; align-items: flex-end; gap: 16px; }
  .summary-heading { display: flex; align-items: center; justify-content: space-between; gap: 12px; }
  .settings-group { padding: 0; }
  .settings-group summary { display: flex; align-items: center; justify-content: space-between; gap: 12px; padding: 14px 18px; cursor: pointer; list-style: none; }
  .settings-group summary::-webkit-details-marker { display: none; }
  .settings-group summary > span:first-child, .setting-item > span:first-child { display: flex; flex-direction: column; gap: 3px; min-width: 0; }
  .settings-group summary strong { font-size: 14px; }
  .settings-group small { color: var(--text-secondary); font-size: 12px; }
  .chevron { color: var(--text-secondary); font-size: 22px; line-height: 1; transition: transform 160ms ease; }
  .settings-group[open] .chevron { transform: rotate(180deg); }
  .setting-grid { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 8px; padding: 0 18px 16px; }
  .setting-item { display: flex; align-items: center; justify-content: space-between; gap: 10px; min-width: 0; min-height: 58px; text-align: left; }
  .setting-item > span:last-child { color: var(--text-secondary); font-size: 22px; line-height: 1; }
  .settings-group :global(.reminder) { margin: 0 18px 16px; background: var(--page-bg); }
  .summary-heading h2 { margin: 0; }
  .annual-summary { display: flex; flex-direction: column; gap: 10px; }
  .summary-figures { display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)); gap: 10px; }
  .summary-figures div { display: flex; flex-direction: column; gap: 5px; padding: 14px 16px; background: var(--card-bg); border: 1px solid var(--border); border-radius: var(--radius); }
  .summary-figures span { color: var(--text-secondary); font-size: 12px; }
  .summary-figures strong { font-size: 17px; overflow-wrap: anywhere; }
  .summary-figures div:nth-child(2) { background: var(--accent-bg); }
  .state { display: inline-flex; align-items: center; gap: 6px; color: var(--text-secondary); font-size: 12px; white-space: nowrap; }
  .state-dot { width: 7px; height: 7px; border-radius: 50%; background: var(--text-secondary); }
  .state-dot.beating { background: var(--pulse); }
  .table-wrap { overflow-x: auto; }
  .table-wrap :global(table) { min-width: 690px; }
  .top-preferred .sidebar { width: 0; padding-left: 0; padding-right: 0; border-right-width: 0; }
  .top-preferred .sidebar > * { opacity: 0; transform: translateX(-8px); }
  .top-preferred .top-navigation-shell { max-height: 64px; }
  .top-preferred .top-navigation { opacity: 1; transform: translateY(0); }
  .macos .layout-button { left: 96px; }
  .macos .brand { left: 138px; }
  .macos .workspace { padding-top: 54px; }
  .macos.top-preferred .workspace { padding-top: 0; }
  @media (max-width: 899px) {
    .layout-button { display: none; }
    .brand { left: 16px; }
    .macos .brand { left: 96px; }
    main { padding: 22px 20px 30px; }
  }
  @media (prefers-reduced-motion: reduce) {
    .sidebar, .sidebar > *, .top-navigation-shell, .top-navigation, .chevron { transition: none; }
  }
  @media (max-width: 600px) {
    .top-navigation button { padding: 8px; gap: 5px; }
    .top-navigation button span { display: none; }
    .page-header { flex-wrap: wrap; }
    .today-status :global(.heartbeat) { display: none; }
    .summary-figures { grid-template-columns: 1fr; }
    .setting-grid { grid-template-columns: 1fr; }
  }
</style>
