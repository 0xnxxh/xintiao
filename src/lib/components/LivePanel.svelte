<script lang="ts">
  // 点击菜单栏 / 托盘图标弹出的面板。
  import { hidePanel, onPanelOpen, onPanelPin, panelPinned, resizePanel, showMain, showMainSettings, togglePanelPin } from "$lib/api";
  import { onMount } from "svelte";
  import { app } from "$lib/app.svelte";
  import LiveAmount from "$lib/components/LiveAmount.svelte";
  import Heartbeat from "$lib/components/Heartbeat.svelte";
  import NavIcon from "$lib/components/NavIcon.svelte";
  import BrandMark from "$lib/components/BrandMark.svelte";
  import Segmented from "$lib/components/Segmented.svelte";
  import ClockEditor from "$lib/components/ClockEditor.svelte";
  import ClockOvertime from "$lib/components/ClockOvertime.svelte";
  import Calendar from "$lib/components/Calendar.svelte";
  import { formatMoney, HIDDEN } from "$lib/format";
  import { basisLabels, stateSubtitle, stateTitle } from "$lib/labels";
  import type { AmountBasis, ClockEntry } from "$lib/types";

  const view = $derived(app.view);
  let selectedBasis = $state<AmountBasis | null>(null);
  const activeBasis = $derived(selectedBasis && view?.settings.basisTabs.includes(selectedBasis) ? selectedBasis : view?.settings.basis ?? "gross");
  const tick = $derived(app.tick ? { ...app.tick, dashboard: app.tick.dashboards[activeBasis] } : null);
  const dashboard = $derived(tick?.dashboard ?? null);
  const blurred = $derived(view?.settings.blurred ?? false);

  let totalsExpanded = $state<boolean | null>(null);
  let panelContent: HTMLElement;
  let quickMenu = $state<HTMLDetailsElement>();
  let clockBusy = $state(false);
  let privacyBusy = $state(false);
  async function toggleBlur() {
    privacyBusy = true;
    try { await app.updateSettings({ blurred: !blurred }); }
    finally { privacyBusy = false; }
  }
  let confirmingLateClockOut = $state(false);
  let lateClockEntry = $state<ClockEntry | null>(null);
  let recovery = $state<{ entry: ClockEntry; suggestedEnd: number | null } | null>(null);
  let estimatingClockDate = $state<string | null>(null);
  let pinned = $state(false);
  let pinBusy = $state(false);
  let quickMode = $state<"leave" | "overtime" | null>(null);
  let recordNotice = $state("");
  const showTotals = $derived(totalsExpanded ?? view?.settings.totalsDisplay === "expanded");
  const clockOpen = $derived(view?.profile?.clockEntries?.some((entry) => entry.endedAt == null) ?? false);
  const completedClock = $derived(view?.profile?.clockEntries?.find((entry) =>
    entry.workDate === dashboard?.snapshot.workDate && entry.endedAt != null
    && !view?.profile?.overtimeEntries?.some((item) => item.date === entry.workDate)) ?? null);
  const reviewDue = $derived(!!view?.profile && view.computedYear > 0
    && (view.profile.lastAnnualReviewYear === undefined || view.profile.lastAnnualReviewYear < view.computedYear));

  const money = (value: string, available = true) =>
    available ? `¥ ${blurred ? HIDDEN : formatMoney(value)}` : "—";

  onMount(() => {
    const resetBasis = () => { if (!document.hidden) { selectedBasis = null; if (quickMenu) quickMenu.open = false; } };
    const closeQuickMenu = (event: PointerEvent) => {
      if (quickMenu?.open && !quickMenu.contains(event.target as Node)) quickMenu.open = false;
    };
    document.addEventListener("visibilitychange", resetBasis);
    document.addEventListener("pointerdown", closeQuickMenu);
    const stop = onPanelPin((value) => (pinned = value));
    const stopOpen = onPanelOpen(() => { selectedBasis = null; if (quickMenu) quickMenu.open = false; });
    stop.then(() => panelPinned()).then((value) => (pinned = value)).catch((error) => (app.error = String(error)));
    let targetHeight = 0;
    let resizing = false;
    let stopped = false;
    async function syncHeight(height: number) {
      targetHeight = Math.ceil(height);
      if (resizing || !targetHeight) return;
      resizing = true;
      do {
        const heightToApply = targetHeight;
        try { await resizePanel(heightToApply); }
        catch (error) { app.error = String(error); break; }
        if (heightToApply === targetHeight) break;
      } while (!stopped);
      resizing = false;
    }
    const observer = new ResizeObserver(() => void syncHeight(panelContent.getBoundingClientRect().height));
    observer.observe(panelContent);
    return () => { document.removeEventListener("visibilitychange", resetBasis); document.removeEventListener("pointerdown", closeQuickMenu); stopped = true; observer.disconnect(); void stop.then((unlisten) => unlisten()); void stopOpen.then((unlisten) => unlisten()); };
  });

  async function togglePin() {
    if (pinBusy) return;
    pinBusy = true;
    try { pinned = await togglePanelPin(); }
    catch (error) { app.error = String(error); }
    finally { pinBusy = false; }
  }

  async function openMain() {
    try {
      await showMain();
      await hidePanel();
    } catch (error) {
      app.error = String(error);
    }
  }

  async function openReview() {
    try {
      await showMainSettings();
      await hidePanel();
    } catch (error) {
      app.error = String(error);
    }
  }
  async function clock(action: "in" | "out" | "outConfirmed" | "undo") {
    const current = action === "out" ? view?.profile?.clockEntries?.find((entry) => entry.endedAt == null) : null;
    const expected = action === "outConfirmed" ? lateClockEntry : current ? structuredClone($state.snapshot(current)) : null;
    clockBusy = true;
    const saved = await app.clock(action, expected ?? undefined);
    confirmingLateClockOut = !saved && action === "out" && !!app.error?.includes("超过 24 小时");
    lateClockEntry = confirmingLateClockOut ? expected : null;
    clockBusy = false;
  }
</script>

<svelte:window
  onkeydown={(event) => {
    if (event.key === "Escape" && quickMenu?.open) {
      quickMenu.open = false;
      quickMenu.querySelector("summary")?.focus();
    } else if (event.key === "Escape" && !quickMode && !recovery && !estimatingClockDate) {
      void hidePanel();
    }
  }}
/>

<main bind:this={panelContent}>
  {#if quickMode && view?.profile && tick}
    <header data-tauri-drag-region={pinned ? "deep" : undefined} title={pinned ? "拖动移动面板" : undefined}>
      <button onclick={() => (quickMode = null)}>返回</button>
      <h1>今天{quickMode === "leave" ? "请假" : "加班"}</h1>
    </header>
    {#if app.error}<p class="warning" role="alert">{app.error}</p>{/if}
    {#key quickMode}
      <Calendar profile={view.profile} today={tick.today} {quickMode} onQuickClose={(message) => {
        quickMode = null;
        if (message) recordNotice = message;
      }} />
    {/key}
  {:else}
  {#if app.error}
    <p class="warning" role="alert">{app.error}</p>
  {/if}
  {#if view?.privacyError}<p class="warning" role="alert">{view.privacyError}</p>{/if}
  {#if view && reviewDue}
    <section>
      <div class="row"><span>{view.computedYear} 年设置待核对</span><button onclick={openReview}>前往设置</button></div>
    </section>
  {/if}
  {#if tick?.missedClockOut && view?.profile}
    <section>
      <p>{tick.missedClockOut.entry.workDate} 的打卡尚未结束</p>
      <p class="caption secondary">可能忘记打下班卡，也可能仍在工作；请核对实际时间。</p>
      <button onclick={() => { app.error = null; recovery = structuredClone($state.snapshot(tick.missedClockOut!)); }}>补记下班</button>
    </section>
  {/if}
  {#if recovery && view?.profile}
    <ClockEditor profile={view.profile} date={recovery.entry.workDate} entry={recovery.entry} {recovery} onclose={() => (recovery = null)} />
  {/if}
  {#if view && tick && dashboard}
    <header data-tauri-drag-region={pinned ? "deep" : undefined} title={pinned ? "拖动移动面板" : undefined}>
      <BrandMark size={26} />
      <h1>薪跳</h1>
      <span class="caption secondary">{tick.onLeave ? "请假 · " : ""}{stateTitle(dashboard.snapshot.state)}</span>
      <span class="spacer"></span>
      {#if view.profile}
        <details class="quick-menu" bind:this={quickMenu}>
          <summary class="icon-action" aria-label="添加加班或请假" title={blurred ? "恢复显示金额后可记录" : "添加加班或请假"}>＋</summary>
          <div class="quick-options">
            <button disabled={blurred} onclick={() => { app.error = null; recordNotice = ""; quickMode = "overtime"; }}>加班</button>
            <button disabled={blurred} onclick={() => { app.error = null; recordNotice = ""; quickMode = "leave"; }}>请假</button>
          </div>
        </details>
      {/if}
      <button class="plain icon-action" aria-label="打开主界面" title="打开主界面" onclick={openMain}><NavIcon name="open-main" /></button>
      <button class="plain icon-action" aria-label={blurred ? "显示金额" : "隐藏金额"} title={blurred ? "显示金额" : "隐藏金额"} disabled={privacyBusy} onclick={toggleBlur}>
        <NavIcon name={blurred ? "eye" : "eye-off"} />
      </button>
      <button class="plain icon-action" class:pinned aria-label={pinned ? "取消钉住" : "钉住"} title={pinned ? "取消钉住" : "钉住"} aria-pressed={pinned} disabled={pinBusy} onclick={togglePin}><NavIcon name="pin" /></button>
    </header>

    <section class="hero">
      <div class="hero-heading">
        <div>
          <p class="hero-label">今日已赚 · {basisLabels[activeBasis]}</p>
          {#key activeBasis}<LiveAmount {tick} {blurred} mode={view.settings.appearance.amountMotion} font={view.settings.appearance.amountFont} />{/key}
          <p class="caption secondary digits">{stateSubtitle(dashboard, blurred)}</p>
        </div>
        <Heartbeat active={tick.earning && !blurred} />
      </div>
      {#if view.settings.showBasisTabs && view.settings.basisTabs.length > 1}
        <Segmented
          label="金额口径"
          value={activeBasis}
          options={view.settings.basisTabs.map((basis): [AmountBasis, string] => [basis, basisLabels[basis]])}
          onchange={(basis) => (selectedBasis = basis)}
        />
      {/if}
      <div>
        <div class="row caption secondary">
          <span>今日进度</span>
          <span class="digits">
            {dashboard.snapshot.amountAvailable ? `${Math.floor(tick.dayProgress * 100)}%` : "—"}
          </span>
        </div>
        {#if dashboard.snapshot.amountAvailable}
          <div class="track" aria-hidden="true">
            <div style:width={`${Math.min(Math.max(tick.dayProgress, 0), 1) * 100}%`}></div>
          </div>
        {/if}
      </div>
    </section>

    {#if view.profile?.clockRecordingEnabled || clockOpen || tick.canUndoClock || completedClock}
      <section>
        <div class="row">
          <span>{clockOpen ? "已上班打卡" : "打卡"}</span>
          <div>
            {#if tick.canUndoClock}
              <button disabled={clockBusy} onclick={() => clock("undo")}>撤销打卡</button>
            {/if}
            {#if clockOpen || view.profile?.clockRecordingEnabled}
              <button disabled={clockBusy} onclick={() => clock(clockOpen ? "out" : "in")}>
                {clockOpen ? "下班打卡" : "上班打卡"}
              </button>
            {/if}
          </div>
        </div>
        {#if app.clockNotice}
          <p class="caption secondary" role="status">{app.clockNotice}</p>
        {/if}
        {#if view.unlockClockMessage}
          <p class="caption" class:warning={view.unlockClockMessage.isError} role={view.unlockClockMessage.isError ? "alert" : "status"}>{view.unlockClockMessage.text}</p>
        {/if}
        {#if completedClock && !blurred}
          <button onclick={() => { app.error = null; estimatingClockDate = completedClock.workDate; }}>从打卡估算加班</button>
        {/if}
        {#if confirmingLateClockOut}
          <p class="caption warning">这次打卡已超过 24 小时，将以当前时间作为下班时间；可在日历编辑。</p>
          <button onclick={() => (confirmingLateClockOut = false)} disabled={clockBusy}>取消</button>
          <button onclick={() => clock("outConfirmed")} disabled={clockBusy}>确认下班</button>
        {/if}
      </section>
    {/if}
    {#if estimatingClockDate}
      {#key estimatingClockDate}
        <ClockOvertime date={estimatingClockDate} onclose={(message) => { estimatingClockDate = null; if (message) app.clockNotice = message; }} />
      {/key}
    {/if}

    {#if view.settings.totalsDisplay !== "hidden"}
      <section class="totals">
        <button
          class="plain row heading"
          aria-expanded={showTotals}
          onclick={() => (totalsExpanded = !showTotals)}
        >
          <span>累计数据</span>
          <span aria-hidden="true">{showTotals ? "▴" : "▾"}</span>
        </button>
        {#if showTotals}
          <div class="row">
            <span class="secondary">本月累计</span>
            <span class="digits">{money(dashboard.snapshot.monthToDate, dashboard.snapshot.amountAvailable)}</span>
          </div>
          <div class="row">
            <span class="secondary">本年累计</span>
            <span class="digits">{money(dashboard.yearToDate, dashboard.yearToDateAvailable)}</span>
          </div>
          <div class="row">
            <span class="secondary">公积金账户本年累计</span>
            <span class="digits">{money(dashboard.housingFundYearToDate)}</span>
          </div>
          <div class="row">
            <span class="secondary">距发薪日</span>
            <span>
              {#if !dashboard.paydayAvailable}
                不可计算
              {:else if dashboard.daysToPayday === 0}
                今天
              {:else}
                {dashboard.daysToPayday} 天
              {/if}
            </span>
          </div>
          {#if view.paydayHolidaysMissing}
            <p class="caption warning">部分发薪日因节假日未收录，按工作制估算。</p>
          {/if}
        {/if}
      </section>
    {/if}

    {#if recordNotice}<p class="caption secondary" role="status">{recordNotice}</p>{/if}

    {#if view.holidaysMissing}
      <p class="caption income">本年节假日未收录，工作日暂按周末规则推算</p>
    {/if}
  {:else if view?.problem}
    <p class="warning" role="alert">{view.problem}</p>
    {#if view.profile}
      <p class="caption secondary">可以在设置里更换城市或核对档案。</p>
    {/if}
  {:else if view}
    <p class="secondary">还没有填写城市和月薪</p>
    <button onclick={openMain}>开始设置</button>
  {/if}

  {/if}
</main>

<style>
  :global(body) {
    background: var(--card-bg);
  }

  main {
    display: flex;
    flex-direction: column;
    gap: 14px;
    padding: 18px;
  }

  header,
  .row,
  .icon-action {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  header { flex-wrap: wrap; gap: 6px; }
  .icon-action { padding: 5px; border-radius: 6px; }
  .icon-action.pinned { color: var(--brand); background: var(--accent-bg); }
  .quick-menu { position: relative; }
  .quick-menu summary { list-style: none; cursor: pointer; font-size: 22px; line-height: 18px; }
  .quick-menu summary::-webkit-details-marker { display: none; }
  .quick-options { position: absolute; z-index: 3; right: 0; top: 100%; display: grid; min-width: 90px; padding: 4px; background: var(--card-bg); border: 1px solid var(--border); border-radius: 9px; box-shadow: 0 6px 20px #0002; }
  .quick-options button { border: 0; text-align: left; }

  .row {
    justify-content: space-between;
  }

  h1 {
    font-size: 14px;
  }

  .spacer {
    flex: 1;
  }

  .hero {
    display: flex;
    flex-direction: column;
    gap: 14px;
    padding: 16px;
    border-radius: 12px;
    background: linear-gradient(135deg, var(--accent-bg), color-mix(in srgb, var(--accent-bg) 55%, var(--card-bg)));
  }
  .hero-heading { display: flex; justify-content: space-between; align-items: flex-start; gap: 4px; }
  .hero-heading :global(.heartbeat) { margin-top: 2px; }
  .hero-heading :global(.heartbeat svg) { width: 58px; }
  .hero-label { font-weight: 650; margin-bottom: 5px; }
  .hero-heading .caption { margin-top: 6px; }

  .track {
    height: 8px;
    margin-top: 6px;
    border-radius: 4px;
    background: var(--brand-track);
    overflow: hidden;
  }

  .track div {
    height: 100%;
    border-radius: 4px;
    background: var(--brand);
  }

  .totals {
    display: flex;
    flex-direction: column;
    gap: 9px;
  }

  .heading {
    width: 100%;
    font-weight: 500;
  }

  .income {
    color: var(--income);
  }

</style>
