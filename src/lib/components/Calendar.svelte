<script lang="ts">
  import { untrack } from "svelte";
  import { app } from "$lib/app.svelte";
  import { calendarDays, sickPreview } from "$lib/api";
  import { formatPercent, parseMoneyInput, parsePercentRate, rateToPercent } from "$lib/format";
  import { dayGridMove, businessTripAction, calendarSelection, formatHours, overtimeDefaults, overtimeMinutes as calculateOvertimeMinutes, parseHours } from "$lib/calendar-ux";
  import type { CalendarAction, CalendarDay, ClockEntry, LeaveDuration, LeaveEntry, LeaveKind, OvertimeEntry, SickPreview, UserProfile } from "$lib/types";
  import RecordEditor from "./RecordEditor.svelte";
  import CalendarRules from "./CalendarRules.svelte";
  import ClockEditor from "./ClockEditor.svelte";
  import ClockOvertime from "./ClockOvertime.svelte";
  import SickPayPreview from "./SickPayPreview.svelte";
  import FormActions from "$lib/components/FormActions.svelte";
  import ConfirmAction from "./ConfirmAction.svelte";
  import Modal from "./Modal.svelte";

  let { profile, today, quickMode = null, onQuickClose = () => {} }: {
    profile: UserProfile;
    today: string;
    quickMode?: "leave" | "overtime" | null;
    onQuickClose?: (message: string | null) => void;
  } = $props();
  let year = $state(untrack(() => Number(today.slice(0, 4))));
  let month = $state(untrack(() => Number(today.slice(5, 7))));
  let start = $state(untrack(() => today));
  let end = $state(untrack(() => today));
  let anchor = $state("");
  let dragging = $state(false);
  let days = $state<CalendarDay[]>([]);
  let holidaysMissing = $state(false);
  let loading = $state(false);
  let loadError = $state("");
  let notice = $state("");
  let busy = $state(false);
  let mode = $state<"leave" | "overtime">(untrack(() => quickMode ?? "leave"));
  let kind = $state<LeaveKind>("personal");
  let customTypeId = $state("");
  let duration = $state<"fullDay" | "halfDay" | "hours">("fullDay");
  let leaveHours = $state("1");
  let percent = $state(untrack(() => rateToPercent((profile.leaveRules as Record<string, string> | undefined)?.personalPaymentRate ?? "0")));
  let includeRestDays = $state(true);
  let overtimeDuration = $state<"fullDay" | "halfDay" | "hours">("hours");
  let overtimeHours = $state("1");
  let paidNextMonth = $state(false);
  let overtimeKind = $state<"auto" | OvertimeEntry["kind"]>("auto");
  let overtimeCompensated = $state(false);
  let overtimeBase = $state("");
  let overtimeMultiplier = $state("");
  let acceptMissing = $state(false);
  let sickConfirmed = $state(false);
  let useSickTiers = $state(false);
  let useSickMinimum = $state(false);
  let sickStart = $state(untrack(() => today));
  let sickPreviewResult = $state<SickPreview | null>(null);
  let sickPreviewError = $state("");
  let sickPreviewLoading = $state(false);
  let editing = $state<{ type: "leave"; entry: LeaveEntry } | { type: "overtime"; entry: OvertimeEntry } | null>(untrack(() => {
    if (quickMode === "leave") {
      const entry = profile.leaveEntries?.find((item) => item.date === today);
      return entry ? { type: "leave", entry: structuredClone($state.snapshot(entry)) } : null;
    }
    if (quickMode === "overtime") {
      const entry = profile.overtimeEntries?.find((item) => item.date === today);
      return entry ? { type: "overtime", entry: structuredClone($state.snapshot(entry)) } : null;
    }
    return null;
  }));
  let editingClock = $state<{ date: string; entry: ClockEntry | null } | null>(null);
  let estimatingClockDate = $state<string | null>(null);
  let request = 0;
  let recordOpen = $state(false);
  let showRules = $state(false);
  let quickDefaultsApplied = false;

  const dayLabels = { workday: "上班", makeupWorkday: "补班", restDay: "休息", adjustedRest: "调休", statutoryHoliday: "法定假" };
  const leaveLabels = { personal: "事假", unpaid: "无薪假", sick: "病假", paid: "带薪假", custom: "自定义请假" };
  const overtimeLabels = { weekday: "工作日", restDay: "休息日", statutoryHoliday: "法定假日" };
  const selectedLeaves = $derived((profile.leaveEntries ?? []).filter((entry) => entry.date >= start && entry.date <= end));
  const selectedOvertime = $derived((profile.overtimeEntries ?? []).filter((entry) => entry.date >= start && entry.date <= end));
  const selectedClocks = $derived((profile.clockEntries ?? []).filter((entry) => entry.workDate >= start && entry.workDate <= end));
  const validRange = $derived(start !== "" && end !== "" && start <= end);
  const selectionAction = $derived(calendarSelection(days, start, end));
  const tripAction = $derived(businessTripAction(profile.businessTripDates ?? [], start, end));
  const leaveMinutes = $derived(parseHours(leaveHours, 1440));
  const selectedHolidaysMissing = $derived(profile.followsHolidays && holidaysMissing
    && (start.slice(0, 4) === String(year) || end.slice(0, 4) === String(year)));
  const rate = $derived(parsePercentRate(percent));
  const leading = $derived(days.length ? weekdayOffset(days[0].date) : 0);
  const sickStartValid = $derived(!useSickTiers || (sickStart !== "" && sickStart <= start));
  const overtimeBaseValue = $derived(overtimeBase.trim() ? parseMoneyInput(overtimeBase) : undefined);
  const overtimeMultiplierValid = $derived(overtimeMultiplier.trim() === "" || (/^\d+(\.\d+)?$/.test(overtimeMultiplier) && /[1-9]/.test(overtimeMultiplier)));
  const overtimeMinutes = $derived(calculateOvertimeMinutes(profile.schedule, overtimeDuration, overtimeHours));
  const overtimeValid = $derived(overtimeMinutes !== null
    && overtimeBaseValue !== null && overtimeMultiplierValid
    && !(app.view?.settings.blurred && (overtimeBase.trim() || overtimeMultiplier.trim())));

  $effect(() => {
    const displayedYear = year;
    const displayedMonth = month;
    profile;
    const currentRequest = ++request;
    loading = true;
    loadError = "";
    calendarDays(displayedYear, displayedMonth).then((result) => {
      if (currentRequest !== request) return;
      days = result.days;
      holidaysMissing = result.holidaysMissing;
      if (quickMode === "overtime" && !editing && !quickDefaultsApplied) {
        applyOvertimeDefaults(result.days.find((day) => day.date === today));
        quickDefaultsApplied = true;
      }
    }).catch((error) => {
      if (currentRequest !== request) return;
      days = [];
      loadError = `读取日历失败：${error}`;
    }).finally(() => {
      if (currentRequest === request) loading = false;
    });
  });

  $effect(() => {
    const active = kind === "sick" && mode === "leave" && !app.view?.settings.blurred;
    const selectedRate = rate;
    const selectedStart = start;
    const selectedEnd = end;
    const tierStart = useSickTiers ? sickStart : undefined;
    const includeRest = includeRestDays;
    profile;
    useSickMinimum;
    sickConfirmed = false;
    sickPreviewResult = null;
    sickPreviewError = "";
    sickPreviewLoading = false;
    if (!active || !selectedRate || !validRange || !sickStartValid || (duration === "hours" && leaveMinutes === null)) return;
    const selectedDuration: LeaveDuration = duration === "hours"
      ? { minutes: { _0: leaveMinutes! } }
      : duration === "halfDay" ? { halfDay: {} } : { fullDay: {} };
    let cancelled = false;
    sickPreviewLoading = true;
    sickPreview({
      start: selectedStart, end: selectedEnd, duration: selectedDuration, paymentRate: selectedRate,
      includeRestDays: includeRest, sickLeaveStart: tierStart,
    }).then((result) => {
      if (!cancelled) sickPreviewResult = result;
    }).catch((error) => {
      if (!cancelled) sickPreviewError = String(error);
    }).finally(() => {
      if (!cancelled) sickPreviewLoading = false;
    });
    return () => { cancelled = true; };
  });

  function weekdayOffset(date: string): number {
    const [yearPart, monthPart, dayPart] = date.split("-").map(Number);
    const value = new Date(0);
    value.setFullYear(yearPart, monthPart - 1, dayPart);
    return (value.getDay() + 6) % 7;
  }

  function moveMonth(delta: number) {
    let nextYear = year;
    let nextMonth = month + delta;
    if (nextMonth < 1) { nextYear--; nextMonth = 12; }
    if (nextMonth > 12) { nextYear++; nextMonth = 1; }
    if (nextYear >= 1 && nextYear <= 9999) { year = nextYear; month = nextMonth; }
  }

  let focusDate = $state("");
  const tabStop = $derived([focusDate, start, today].find((date) => days.some((day) => day.date === date)) ?? days[0]?.date);

  function dayKeydown(event: KeyboardEvent, index: number) {
    const next = dayGridMove(event.key, index, days.length, leading);
    if (next === null) return;
    event.preventDefault();
    (event.currentTarget as HTMLElement).parentElement?.querySelectorAll<HTMLButtonElement>("button.day")[next]?.focus();
  }

  function select(date: string, extend = false) {
    if (!extend || !anchor) anchor = date;
    start = date < anchor ? date : anchor;
    end = date > anchor ? date : anchor;
    notice = "";
  }

  async function act(action: CalendarAction) {
    if (!validRange || busy) return;
    busy = true;
    notice = "";
    const result = await app.calendar(start, end, action);
    notice = result ?? "";
    busy = false;
    if (result !== null && (action.type === "leave" || action.type === "overtime")) recordOpen = false;
    if (quickMode && result !== null) onQuickClose(result);
  }

  function applyOvertimeDefaults(day: CalendarDay | undefined) {
    const defaults = overtimeDefaults(day?.dayType, start !== end);
    overtimeKind = defaults.kind;
    overtimeDuration = defaults.duration;
    overtimeHours = "1";
    overtimeCompensated = false;
  }

  function openRecord(next: "leave" | "overtime") {
    app.error = null;
    acceptMissing = false;
    mode = next;
    if (next === "overtime") applyOvertimeDefaults(days.find((day) => day.date === start));
    recordOpen = true;
  }

  function changeKind(value: LeaveKind) {
    kind = value;
    useSickTiers = false;
    useSickMinimum = false;
    sickStart = start;
    if (value === "custom") {
      const selected = profile.customLeaveTypes?.find((item) => item.id === customTypeId) ?? profile.customLeaveTypes?.[0];
      customTypeId = selected?.id ?? "";
      percent = rateToPercent(selected?.paymentRate ?? "0");
      sickConfirmed = false;
      return;
    }
    const rules = profile.leaveRules as Record<string, string> | undefined;
    const key = `${value}PaymentRate`;
    const defaults = { personal: "0", unpaid: "0", sick: "0.6", paid: "1" };
    const selected = rules?.[key] ?? defaults[value];
    percent = rateToPercent(selected);
    sickConfirmed = false;
  }

  function addLeave() {
    if (!rate || (duration === "hours" && leaveMinutes === null) || (kind === "sick" && (!sickConfirmed || !sickStartValid || !sickPreviewResult || app.view?.settings.blurred))) return;
    const leaveDuration: LeaveDuration = duration === "hours"
      ? { minutes: { _0: leaveMinutes! } }
      : duration === "halfDay" ? { halfDay: {} } : { fullDay: {} };
    void act({
      type: "leave", kind, customTypeId: kind === "custom" ? customTypeId : undefined,
      duration: leaveDuration, paymentRate: rate, includeRestDays, acceptMissingHolidays: acceptMissing,
      sickLeaveStart: kind === "sick" && useSickTiers ? sickStart : undefined,
      expectedSickPreview: kind === "sick" && useSickMinimum && sickPreviewResult
        ? structuredClone($state.snapshot(sickPreviewResult)) : undefined,
    });
  }

  async function removeClock(entry: ClockEntry) {
    if (busy) return;
    busy = true;
    if (await app.clockRecord({ type: "remove", date: entry.workDate, expected: structuredClone($state.snapshot(entry)) })) {
      notice = "已删除打卡记录。";
    }
    busy = false;
  }
</script>

<svelte:window onpointerup={() => (dragging = false)} />

{#if !quickMode}
<section class="card calendar">
  <div class="heading">
    <h2>工作日历</h2>
    <div class="navigation">
      <button type="button" aria-label="上个月" onclick={() => moveMonth(-1)}>‹</button>
      <strong>{year} 年 {month} 月</strong>
      <button type="button" aria-label="下个月" onclick={() => moveMonth(1)}>›</button>
      <button type="button" onclick={() => { year = Number(today.slice(0, 4)); month = Number(today.slice(5, 7)); select(today); }}>今天</button>
    </div>
  </div>
  {#if loading}<p class="secondary">正在读取日历…</p>{/if}
  {#if loadError}<p class="warning" role="alert">{loadError}</p>{/if}
  {#if holidaysMissing && profile.followsHolidays}
    <p class="caption secondary">{year} 年节假日未收录，暂按工作制和单日调整推算。</p>
  {/if}
  <div class="layout">
    <div>
      <div class="grid weekdays" aria-hidden="true">
        {#each ["一", "二", "三", "四", "五", "六", "日"] as weekday}<span>{weekday}</span>{/each}
      </div>
      <div class="grid">
        {#each Array(leading) as _}<span></span>{/each}
        {#each days as day, index (day.date)}
          <button
            type="button"
            class="day"
            tabindex={day.date === tabStop ? 0 : -1}
            onfocus={() => (focusDate = day.date)}
            onkeydown={(event) => dayKeydown(event, index)}
            class:selected={day.date >= start && day.date <= end}
            class:today={day.date === today}
            aria-label={`${day.date} ${dayLabels[day.dayType]}${day.trip ? " 出差" : ""}${day.leave ? " 请假" : ""}${day.overtime ? " 加班" : ""}${day.clock ? " 打卡" : ""}`}
            aria-pressed={day.date >= start && day.date <= end}
            onpointerdown={(event) => { if (event.button === 0) { event.preventDefault(); dragging = true; select(day.date, event.shiftKey); } }}
            onpointerenter={() => { if (dragging) { includeRestDays = true; select(day.date, true); } }}
            onclick={(event) => { if (event.detail === 0) select(day.date, event.shiftKey); }}
          >
            <span>{Number(day.date.slice(8))}</span>
            <small>{dayLabels[day.dayType]}{day.overridden ? " ·" : ""}</small>
            <small class="markers">{day.trip ? "差 " : ""}{day.leave ? "假 " : ""}{day.overtime ? "加 " : ""}{day.clock ? "卡" : ""}</small>
          </button>
        {/each}
      </div>
      <p class="caption secondary hint">拖选日期或按住 Shift 点击可选择范围；也可直接输入日期。· 表示手动调整。</p>
    </div>
    <div class="selection">
      <h3>所选日期</h3>
      <label class="field">开始 <input type="date" bind:value={start} oninput={() => (includeRestDays = false)} /></label>
      <label class="field">结束 <input type="date" bind:value={end} oninput={() => (includeRestDays = false)} /></label>
      {#if !validRange}<p class="warning" role="alert">请填写有效日期，结束日期不能早于开始日期。</p>{/if}
      <div class="buttons">
        <button class="primary" disabled={!validRange || busy || app.view?.settings.blurred} onclick={() => openRecord("leave")}>请假</button>
        <button disabled={!validRange || busy || app.view?.settings.blurred} onclick={() => openRecord("overtime")}>加班</button>
        {#if selectionAction !== "rest"}<button disabled={!validRange || busy} onclick={() => act({ type: "workday", works: true })}>设为上班</button>{/if}
        {#if selectionAction !== "work"}<button disabled={!validRange || busy} onclick={() => act({ type: "workday", works: false })}>设为休息</button>{/if}
      </div>
      <details>
        <summary>更多操作</summary>
        <div class="buttons more-actions">
          <button disabled={!validRange || busy} onclick={() => act({ type: "workday", works: null })}>恢复默认</button>
          <button disabled={!tripAction || busy} onclick={() => tripAction && act({ type: "trip", enabled: tripAction.enabled })}>{tripAction?.label ?? "标记出差"}</button>
          <button disabled={!validRange || start !== end || busy} onclick={() => {
            app.error = null;
            const entry = profile.clockEntries?.find((item) => item.workDate === start);
            editingClock = { date: start, entry: entry ? structuredClone($state.snapshot(entry)) : null };
          }}>补录或编辑打卡</button>
          <button onclick={() => (showRules = true)}>请假与加班规则</button>
        </div>
      </details>
      {#if notice}<p class="caption" role="status">{notice}</p>{/if}
      {#if app.error}<p class="caption warning" role="alert">{app.error}</p>{/if}
    </div>
  </div>
</section>
{/if}

{#snippet recordForm()}
<section class="card editor">
  <h2>{mode === "leave" ? "请假" : "加班"}</h2>
  <p class="secondary caption">应用于 {start} 至 {end}。已有记录不会覆盖。</p>
  {#if mode === "leave"}
    <label class="field">类型
      <select value={kind} onchange={(event) => changeKind(event.currentTarget.value as LeaveKind)}>
        <option value="personal">事假</option><option value="unpaid">无薪假</option><option value="sick">病假</option><option value="paid">带薪假</option>
        {#if profile.customLeaveTypes?.length}<option value="custom">自定义请假</option>{/if}
      </select>
    </label>
    {#if kind === "custom"}
      <label class="field">自定义类型
        <select value={customTypeId} onchange={(event) => {
          customTypeId = event.currentTarget.value;
          const selected = profile.customLeaveTypes?.find((item) => item.id === customTypeId);
          if (selected) percent = rateToPercent(selected.paymentRate);
        }}>
          {#each profile.customLeaveTypes ?? [] as item (item.id)}<option value={item.id}>{item.name}</option>{/each}
        </select>
      </label>
    {/if}
    <label class="field">每天时长
      <select bind:value={duration}><option value="fullDay">全天</option><option value="halfDay">半天</option><option value="hours">按小时</option></select>
    </label>
    {#if duration === "hours"}
      <label class="field">每天小时数 <input type="text" inputmode="decimal" bind:value={leaveHours} /></label>
      {#if leaveMinutes === null}<p class="caption warning">请输入整小时，最多 24 小时。</p>{/if}
    {/if}
    {#if kind === "sick"}
      <label class="field">按病假分档计算 <input type="checkbox" bind:checked={useSickTiers} /></label>
      {#if useSickTiers}
        <label class="field">本次病假起始日期 <input type="date" bind:value={sickStart} /></label>
        <p class="caption secondary">从起始日期算第 1 个自然日，跳过的休息日也计入。基础比例 {rateToPercent(profile.leaveRules?.sickPaymentRate ?? "0.6")}%{#each profile.leaveRules?.sickTiers ?? [] as tier}；第 {tier.startDay} 天起 {rateToPercent(tier.paymentRate)}%{/each}。</p>
        {#if !sickStartValid}<p class="caption warning">病假起始日期不能晚于选择范围的开始日期。</p>{/if}
      {/if}
    {/if}
    {#if kind !== "sick" || !useSickTiers}
      <label class="field">支付比例（%） <input type="text" inputmode="decimal" bind:value={percent} /></label>
      {#if !rate}<p class="warning caption">比例须在 0% 至 100% 之间。</p>{/if}
    {/if}
    <label class="field">包含休息日和节假日 <input type="checkbox" bind:checked={includeRestDays} /></label>
    {#if includeRestDays}<p class="caption secondary">包含休息日时也会计算扣款，请核对单位规则。</p>{/if}
    {#if kind === "sick"}
      {#if app.view?.settings.blurred}
        <p class="caption secondary">恢复显示金额后可预览和保存病假。</p>
      {:else}
        <label class="field">按参考下限减少病假扣款 <input type="checkbox" bind:checked={useSickMinimum} /></label>
        <p class="caption secondary">按当地最低工资的 80% 逐日比较；只减少扣款，不补足月薪。请核对当地及单位规则。</p>
        {#if sickPreviewLoading}<p class="caption secondary">正在计算病假预览…</p>{/if}
        {#if sickPreviewError}<p class="caption warning" role="alert">{sickPreviewError}</p>{/if}
        {#if sickPreviewResult}
          <SickPayPreview preview={sickPreviewResult} />
          {#if useSickMinimum && sickPreviewResult.days.some((day) => !day.guidance || day.floorAboveSalary)}
            <p class="caption warning">存在缺少最低工资数据或下限高于月薪的日期，不能应用参考下限。</p>
          {/if}
        {/if}
      {/if}
      <label class="field">已核对病假支付比例适用于本人 <input type="checkbox" bind:checked={sickConfirmed} /></label>
    {/if}
    <label class="field">缺少节假日时，已核对并接受按工作制估算 <input type="checkbox" bind:checked={acceptMissing} /></label>
    <FormActions>{#snippet status()}{#if app.error}<p class="caption warning" role="alert">{app.error}</p>{/if}{/snippet}<button class="primary" disabled={!validRange || busy || !rate || (duration === "hours" && leaveMinutes === null) || (kind === "sick" && (!sickConfirmed || !sickStartValid || !sickPreviewResult || !!app.view?.settings.blurred || (useSickMinimum && sickPreviewResult.days.some((day) => !day.guidance || day.floorAboveSalary))))} onclick={addLeave}>保存请假</button></FormActions>
  {:else}
    <label class="field">每天加班时长
      <select bind:value={overtimeDuration}><option value="fullDay">全天</option><option value="halfDay">半天</option><option value="hours">按小时</option></select>
    </label>
    {#if overtimeDuration === "hours"}
      <label class="field">加班小时数 <input type="text" inputmode="decimal" bind:value={overtimeHours} /></label>
    {:else if overtimeMinutes !== null}
      <p class="caption secondary">按每日带薪时长向下取整：{formatHours(overtimeMinutes)} 小时。</p>
    {/if}
    <label class="field">加班类型
      <select value={overtimeKind} onchange={(event) => {
        overtimeKind = event.currentTarget.value as typeof overtimeKind;
        if (overtimeKind !== "restDay") overtimeCompensated = false;
      }}>
        <option value="auto">按日期自动判断</option><option value="weekday">工作日延长</option><option value="restDay">休息日</option><option value="statutoryHoliday">法定假日</option>
      </select>
    </label>
    {#if overtimeKind === "restDay"}<label class="field">已调休（不计加班费） <input type="checkbox" bind:checked={overtimeCompensated} /></label>{/if}
    <label class="field">下月发放 <input type="checkbox" bind:checked={paidNextMonth} /></label>
    {#if !app.view?.settings.blurred}
      <label class="field">自定义月基数（元，留空使用规则） <input type="text" inputmode="decimal" bind:value={overtimeBase} /></label>
      <label class="field">自定义倍数（留空使用规则） <input type="text" inputmode="decimal" bind:value={overtimeMultiplier} /></label>
    {:else if overtimeBase || overtimeMultiplier}
      <p class="caption secondary">恢复显示金额后可保存已有的自定义基数和倍数。</p>
    {/if}
    {#if !overtimeValid}<p class="caption warning">加班时长请输入整小时；请检查基数和倍数。</p>{/if}
    {#if overtimeKind === "auto" || selectedHolidaysMissing}
      <p class="caption secondary">{selectedHolidaysMissing ? "所选日期的节假日未收录，请核对加班类型。" : "按工作日、休息日和法定假日自动选择类型。"}</p>
      <label class="field">缺少节假日时，已核对并接受按工作制估算 <input type="checkbox" bind:checked={acceptMissing} /></label>
    {/if}
    <FormActions>{#snippet status()}{#if app.error}<p class="caption warning" role="alert">{app.error}</p>{/if}{/snippet}<button class="primary" disabled={!validRange || busy || !overtimeValid || (selectedHolidaysMissing && !acceptMissing)} onclick={() => {
      if (overtimeMinutes !== null) void act({ type: "overtime", minutes: overtimeMinutes, paidNextMonth, acceptMissingHolidays: acceptMissing, kind: overtimeKind === "auto" ? undefined : overtimeKind, isCompensated: overtimeCompensated, baseOverride: overtimeBaseValue ?? undefined, multiplier: overtimeMultiplier.trim() || undefined });
    }}>保存加班</button></FormActions>
  {/if}
</section>
{/snippet}

{#if quickMode && !editing}
  {@render recordForm()}
{:else if !quickMode && recordOpen}
  <Modal label={mode === "leave" ? "请假" : "加班"} onclose={() => (recordOpen = false)}>{@render recordForm()}</Modal>
{/if}

{#if !quickMode}
<section class="card records">
  <h2>所选范围内的记录</h2>
  {#if selectedLeaves.length === 0 && selectedOvertime.length === 0 && selectedClocks.length === 0}<p class="secondary">暂无记录。</p>{/if}
  {#each selectedLeaves as entry (entry.id)}
    <div class="record">
      <span>{entry.date} · {entry.customTypeName ?? leaveLabels[entry.kind]} · {"fullDay" in entry.duration ? "全天" : "halfDay" in entry.duration ? "半天" : `${formatHours(entry.duration.minutes._0)} 小时`} · 支付 {formatPercent(entry.paymentRate)}</span>
      <div class="buttons">
        <button onclick={() => { app.error = null; editing = { type: "leave", entry: structuredClone($state.snapshot(entry)) }; }} disabled={busy || app.view?.settings.blurred}>编辑</button>
        <ConfirmAction disabled={busy} message="确定删除这条请假记录？删除后会重新计算工资。" snapshot={() => structuredClone($state.snapshot(entry))} onconfirm={(expected) => act({ type: "removeLeave", expected })} />
      </div>
    </div>
  {/each}
  {#each selectedOvertime as entry (entry.id)}
    <div class="record">
      <span>{entry.date} · {overtimeLabels[entry.kind]}加班 · {formatHours(entry.minutes)} 小时{entry.isCompensated ? " · 调休" : ""}{entry.paidNextMonth ? " · 下月发放" : ""}</span>
      <div class="buttons">
        <button onclick={() => { app.error = null; editing = { type: "overtime", entry: structuredClone($state.snapshot(entry)) }; }} disabled={busy || app.view?.settings.blurred}>编辑</button>
        <ConfirmAction disabled={busy} message="确定删除这条加班记录？删除后会重新计算工资。" snapshot={() => structuredClone($state.snapshot(entry))} onconfirm={(expected) => act({ type: "removeOvertime", expected })} />
      </div>
    </div>
  {/each}
  {#each selectedClocks as entry (entry.workDate)}
    <div class="record">
      <span>{entry.workDate} · 打卡 · {entry.endedAt === undefined ? "进行中" : "已下班"}</span>
      <div class="buttons">
        <button onclick={() => { app.error = null; editingClock = { date: entry.workDate, entry: structuredClone($state.snapshot(entry)) }; }} disabled={busy}>编辑</button>
        {#if entry.endedAt != null && !profile.overtimeEntries?.some((item) => item.date === entry.workDate)}
          <button disabled={busy || app.view?.settings.blurred} onclick={() => { app.error = null; estimatingClockDate = entry.workDate; }}>从打卡估算加班</button>
        {/if}
        <ConfirmAction disabled={busy} message="确定删除这一天的打卡记录？" snapshot={() => structuredClone($state.snapshot(entry))} onconfirm={removeClock} />
      </div>
    </div>
  {/each}
  {#if app.view?.settings.blurred}<p class="caption secondary">恢复显示金额后可编辑记录。</p>{/if}
</section>
{/if}

{#if editing}
  {#key `${editing.type}-${editing.entry.id}`}
    {#if quickMode}
      <RecordEditor {editing} {profile} onclose={(message) => { editing = null; onQuickClose(message); }} />
    {:else}
      <Modal label="编辑记录" onclose={() => (editing = null)}>
        <RecordEditor {editing} {profile} onclose={(message) => { editing = null; if (message) notice = message; }} />
      </Modal>
    {/if}
  {/key}
{/if}

{#if editingClock}
  {#key `${editingClock.date}-${editingClock.entry?.startedAt ?? "new"}`}
    <Modal label="打卡" onclose={() => (editingClock = null)}>
      <ClockEditor {profile} date={editingClock.date} entry={editingClock.entry} onclose={(saved) => { editingClock = null; if (saved) notice = "已保存打卡记录。"; }} />
    </Modal>
  {/key}
{/if}

{#if estimatingClockDate}
  {#key estimatingClockDate}
    <Modal label="从打卡估算加班" onclose={() => (estimatingClockDate = null)}>
      <ClockOvertime date={estimatingClockDate} onclose={(message) => { estimatingClockDate = null; if (message) notice = message; }} />
    </Modal>
  {/key}
{/if}

{#if showRules}<Modal label="请假与加班规则" onclose={() => (showRules = false)}><CalendarRules {profile} {today} /></Modal>{/if}

<style>
  .calendar, .editor, .records { display: flex; flex-direction: column; gap: 12px; }
  .heading, .navigation, .record { display: flex; align-items: center; gap: 8px; }
  .heading { justify-content: space-between; flex-wrap: wrap; }
  .layout { display: grid; grid-template-columns: minmax(0, 2fr) minmax(220px, 1fr); gap: 18px; }
  .grid { display: grid; grid-template-columns: repeat(7, minmax(0, 1fr)); gap: 4px; }
  .weekdays { text-align: center; color: var(--text-secondary); margin-bottom: 4px; }
  .day { min-width: 0; min-height: 62px; display: flex; flex-direction: column; align-items: flex-start; padding: 5px 7px; }
  .day small { font-size: 10px; color: var(--text-secondary); }
  .day .markers { color: var(--income); }
  .day.selected { background: var(--accent-bg); border-color: var(--brand); }
  .day.today > span { font-weight: 700; color: var(--brand); }
  .hint { margin-top: 8px; }
  .selection, .editor { display: flex; flex-direction: column; gap: 8px; }
  .buttons { display: flex; flex-wrap: wrap; gap: 6px; }
  summary { cursor: pointer; color: var(--text-secondary); }
  .more-actions { margin-top: 8px; }
  .editor input[type="text"] { width: 110px; }
  .editor > button { align-self: flex-end; }
  .record { justify-content: space-between; }
  @media (max-width: 760px) { .layout { grid-template-columns: 1fr; } }
</style>
