<script lang="ts">
  import FormActions from "$lib/components/FormActions.svelte";
  import { useModal } from "$lib/modal";
  // 基本设置：城市、月薪、工作时间、发薪日和显示方式。改动先放在草稿里，点「保存」才写入档案。
  import { untrack } from "svelte";
  import { app } from "$lib/app.svelte";
  import { parseMoneyInput, secondsToTime, timeToSeconds } from "$lib/format";
  import { basisLabels, menuBarStyleLabels, totalsDisplayLabels } from "$lib/labels";
  import type { AmountBasis, CustomCityPolicy, MenuBarStyle, TotalsDisplay, UserProfile } from "$lib/types";
  import WeekPatternFields from "./WeekPatternFields.svelte";
  import LoginItemSettings from "./LoginItemSettings.svelte";
  import ShortcutSettings from "./ShortcutSettings.svelte";
  import CustomCityFields from "./CustomCityFields.svelte";
  import CityPicker from "./CityPicker.svelte";

  let { profile, section = "all" }: { profile: UserProfile; section?: "all" | "work" | "display" } = $props();
  const view = $derived(app.view!);

  // 草稿从档案复制一份；档案被改动（例如保存成功）后，草稿跟着重置
  const copy = () => structuredClone($state.snapshot(profile));
  let draft = $state(untrack(copy));
  let customPolicy = $state<CustomCityPolicy | null>(untrack(() => profile.customCityPolicy ?? null));
  let province = $state(untrack(() => profile.customCityPolicy?.province ?? ""));
  let cityName = $state(untrack(() => profile.customCityPolicy?.name ?? ""));
  let salaryText = $state(untrack(() => profile.monthlySalary));
  let socialText = $state(untrack(() => profile.socialBase ?? ""));
  let housingText = $state(untrack(() => profile.housingBase ?? ""));
  let dirty = $state(false);
  $effect(() => {
    if (!dirty) {
      draft = copy();
      customPolicy = profile.customCityPolicy ? structuredClone($state.snapshot(profile.customCityPolicy)) : null;
      province = profile.customCityPolicy?.province ?? "";
      cityName = profile.customCityPolicy?.name ?? "";
      salaryText = profile.monthlySalary;
      socialText = profile.socialBase ?? "";
      housingText = profile.housingBase ?? "";
    }
  });

  let saving = $state(false);
  let captureBusy = $state(false);
  let captureError = $state("");
  let privacyBusy = $state(false);
  let privacyActionError = $state("");
  async function changeBlur(event: Event) {
    const input = event.currentTarget as HTMLInputElement;
    privacyBusy = true;
    privacyActionError = "";
    if (!await app.updateSettings({ blurred: input.checked })) privacyActionError = app.error ?? "无法更新金额显示。";
    input.checked = app.view?.settings.blurred ?? true;
    privacyBusy = false;
  }
  async function changeAuth(event: Event) {
    const input = event.currentTarget as HTMLInputElement;
    privacyBusy = true;
    privacyActionError = "";
    if (!await app.updateSettings({ unblurRequiresAuth: input.checked })) privacyActionError = app.error ?? "无法更新身份验证设置。";
    input.checked = app.view?.settings.unblurRequiresAuth ?? false;
    privacyBusy = false;
  }
  async function changeUnlockPolicy(event: Event) {
    const select = event.currentTarget as HTMLSelectElement;
    privacyBusy = true;
    privacyActionError = "";
    if (!await app.updateSettings({ unlockPolicy: select.value as typeof view.settings.unlockPolicy })) {
      privacyActionError = app.error ?? "无法更新身份验证设置。";
    }
    select.value = app.view?.settings.unlockPolicy ?? "off";
    privacyBusy = false;
  }
  async function changeCapture(event: Event) {
    const input = event.currentTarget as HTMLInputElement;
    captureBusy = true;
    captureError = "";
    if (!await app.setCaptureProtection(input.checked)) captureError = app.error ?? "无法更新窗口捕获保护。";
    input.checked = app.view?.settings.hideFromCapture ?? true;
    captureBusy = false;
  }
  async function changeBasis(basis: AmountBasis) {
    const basisTabs = view.settings.basisTabs.includes(basis) ? view.settings.basisTabs : [...view.settings.basisTabs, basis];
    await app.updateSettings({ basis, basisTabs });
  }
  async function changeBasisTab(basis: AmountBasis, checked: boolean) {
    const basisTabs = checked
      ? [...view.settings.basisTabs, basis]
      : view.settings.basisTabs.filter((item) => item !== basis);
    await app.updateSettings({ basisTabs });
  }
  let saved = $state(false);
  const salary = $derived(parseMoneyInput(salaryText));
  const socialBase = $derived(socialText.trim() ? parseMoneyInput(socialText) : undefined);
  const housingBase = $derived(housingText.trim() ? parseMoneyInput(housingText) : undefined);
  const paydayValid = $derived(Number.isInteger(draft.payday) && draft.payday >= 1 && draft.payday <= 31);
  const breakEnabled = $derived(
    draft.schedule.breakDisabled !== true &&
      draft.schedule.lunchStart !== undefined &&
      draft.schedule.lunchEnd !== undefined,
  );
  const blocker = $derived(
    view.settings.blurred
      ? "金额已隐藏，恢复显示后可修改"
      : draft.cityID === "custom" && !customPolicy
        ? "请完整填写自定义城市的缴费数据"
      : !salary
        ? "月薪请填正数，最多两位小数"
        : socialBase === null || housingBase === null
          ? "申报基数请填正数，最多两位小数，或留空按月薪计算"
        : !paydayValid
          ? "发薪日请填 1 到 31"
          : null,
  );

  async function save() {
    if (!salary || socialBase === null || housingBase === null || !app.view?.profile) return;
    saving = true;
    const current = structuredClone($state.snapshot(app.view.profile));
    const changes = $state.snapshot(draft);
    saved = await app.saveProfile({
      ...current,
      cityID: changes.cityID,
      customCityPolicy: changes.cityID === "custom" ? $state.snapshot(customPolicy!) : current.customCityPolicy,
      monthlySalary: salary,
      socialBase,
      housingBase,
      schedule: changes.schedule,
      weekPattern: changes.weekPattern,
      followsHolidays: changes.followsHolidays,
      payday: changes.payday,
      paydayAdjustment: changes.paydayAdjustment,
      clockRecordingEnabled: changes.clockRecordingEnabled,
      clockUnlockEnabled: changes.clockUnlockEnabled,
      clockEarningsEnabled: changes.clockEarningsEnabled,
      clockAutoOvertimeEnabled: changes.clockAutoOvertimeEnabled,
    });
    if (saved) {
      dirty = false;
      modal?.close();
    }
    saving = false;
  }

  function setBreakEnabled(enabled: boolean) {
    draft.schedule.breakDisabled = !enabled;
    if (enabled) {
      draft.schedule.lunchStart ??= 12 * 3600;
      draft.schedule.lunchEnd ??= 13 * 3600;
    }
  }
  const modal = useModal();
  const formId = $props.id();
</script>

{#if section !== "display"}
<form
  id={formId}
  class="card"
  onsubmit={(event) => {
    event.preventDefault();
    if (!blocker) void save();
  }}
  oninput={() => {
    dirty = true;
    saved = false;
  }}
>
  <h2>基本设置</h2>
  <CityPicker bind:value={draft.cityID} bind:province bind:cityName cities={view.cities} onselect={(city) => {
    if (city.id !== draft.cityID || city.name !== cityName || city.province !== province) {
      const savedPolicy = profile.customCityPolicy;
      customPolicy = city.id === "custom" && savedPolicy?.name === city.name && (savedPolicy.province ?? "") === city.province
        ? structuredClone($state.snapshot(savedPolicy)) : null;
      dirty = true;
      saved = false;
    }
  }} />
  {#if draft.cityID === "custom" && !view.settings.blurred}
    {#key `${province}-${cityName}`}
      <CustomCityFields bind:value={customPolicy} {province} {cityName} year={view.computedYear} />
    {/key}
  {/if}
  <label class="field">
    初始税前月薪（元）
    {#if view.settings.blurred}
      <span class="secondary">已隐藏</span>
    {:else}
      <input bind:value={salaryText} inputmode="decimal" autocomplete="off" />
    {/if}
  </label>
  {#if (profile.salaryChanges?.length ?? 0) > 0}
    <p class="caption secondary">初始月薪用于第一条调薪生效前；之后使用调薪记录中的金额。</p>
  {/if}
  {#if !view.settings.blurred}
    <label class="field">
      社保申报基数（元）
      <input bind:value={socialText} inputmode="decimal" autocomplete="off" placeholder="留空按月薪" />
    </label>
    <label class="field">
      公积金申报基数（元）
      <input bind:value={housingText} inputmode="decimal" autocomplete="off" placeholder="留空按月薪" />
    </label>
    <p class="caption secondary">留空按当月月薪；填写后使用申报基数，实际缴费仍受当地上下限约束。</p>
  {/if}
  <label class="field">
    上班时间
    <input
      type="time"
      value={secondsToTime(draft.schedule.start)}
      onchange={(e) => (draft.schedule.start = timeToSeconds(e.currentTarget.value) ?? draft.schedule.start)}
    />
  </label>
  <label class="field">
    下班时间
    <input
      type="time"
      value={secondsToTime(draft.schedule.end)}
      onchange={(e) => (draft.schedule.end = timeToSeconds(e.currentTarget.value) ?? draft.schedule.end)}
    />
  </label>
  <label class="field">
    设置休息时段
    <input type="checkbox" checked={breakEnabled} onchange={(e) => setBreakEnabled(e.currentTarget.checked)} />
  </label>
  {#if breakEnabled}
    <label class="field">
      休息开始
      <input
        type="time"
        value={secondsToTime(draft.schedule.lunchStart!)}
        onchange={(e) => (draft.schedule.lunchStart = timeToSeconds(e.currentTarget.value) ?? draft.schedule.lunchStart)}
      />
    </label>
    <label class="field">
      休息结束
      <input
        type="time"
        value={secondsToTime(draft.schedule.lunchEnd!)}
        onchange={(e) => (draft.schedule.lunchEnd = timeToSeconds(e.currentTarget.value) ?? draft.schedule.lunchEnd)}
      />
    </label>
    <label class="field">
      休息时间计薪
      <input type="checkbox" bind:checked={draft.schedule.lunchPaid} />
    </label>
    <p class="caption secondary">结束时间不晚于开始时间时按次日计算；只有与班次重叠的休息时间影响带薪时长。</p>
  {/if}
  <WeekPatternFields bind:pattern={draft.weekPattern} today={app.tick!.today} />
  <label class="field">
    按法定节假日放假和补班
    <input type="checkbox" bind:checked={draft.followsHolidays} />
  </label>
  <label class="field">
    启用打卡
    <input type="checkbox" bind:checked={draft.clockRecordingEnabled} />
  </label>
  {#if draft.clockRecordingEnabled}
    {#if view.unlockClockSupported}
      <label class="field">
        解锁屏幕时自动打上班卡
        <input type="checkbox" bind:checked={draft.clockUnlockEnabled} />
      </label>
      <p class="caption secondary">默认关闭。应用运行时，当天首次解锁会自动打卡，休息日也会记录；已有记录不覆盖，可在一分钟内撤销。撤销后当天不会再次自动打卡，且下班仍需手动记录。</p>
    {:else}
      <p class="caption secondary">当前平台不支持解锁自动打卡。</p>
    {/if}
    <label class="field">
      按打卡时间估算实时收入
      <input type="checkbox" bind:checked={draft.clockEarningsEnabled} />
    </label>
    <label class="field">
      下班时自动记录加班
      <input type="checkbox" bind:checked={draft.clockAutoOvertimeEnabled} />
    </label>
    <p class="caption secondary">自动加班按当前规则估算；请核对时间、类型和休息时段。</p>
  {/if}
  <label class="field">
    每月发薪日
    <input type="number" min="1" max="31" bind:value={draft.payday} />
  </label>
  <label class="field">
    发薪日遇休息日
    <select value={draft.paydayAdjustment ?? "none"} onchange={(event) => {
      draft.paydayAdjustment = event.currentTarget.value as NonNullable<UserProfile["paydayAdjustment"]>;
      dirty = true;
      saved = false;
    }}>
      <option value="none">按原日期</option>
      <option value="previousWorkday">提前到上一工作日</option>
      <option value="nextWorkday">顺延到下一工作日</option>
    </select>
  </label>
  <p class="caption secondary">工作日按工作制、节假日和单日调整判断。缺少节假日时按工作制估算；实际发薪以单位安排为准。</p>
  <FormActions>
    {#snippet status()}
      {#if blocker}
        <p class="caption income" role="status">{blocker}</p>
      {:else if app.error}
        <p class="caption warning" role="alert">{app.error}</p>
      {:else if saved}
        <p class="caption secondary" role="status">已保存</p>
      {/if}
    {/snippet}
    <button type="submit" form={formId} class="primary" disabled={blocker !== null || saving}>保存</button>
  </FormActions>
</form>
{/if}

{#if section !== "work"}
<section class="card">
  <h2>显示</h2>
  <p class="caption secondary">以下选项更改后立即生效，无需保存。</p>
  {#if view.isMacos}
    <label class="field">
      菜单栏显示
      <select
        value={view.settings.menuBarStyle}
        onchange={(e) => app.updateSettings({ menuBarStyle: e.currentTarget.value as MenuBarStyle })}
      >
        {#each Object.entries(menuBarStyleLabels) as [value, label] (value)}
          <option {value}>{label}</option>
        {/each}
      </select>
    </label>
    <label class="field">
      关闭主窗口后保留 Dock 图标
      <input type="checkbox" checked={view.settings.keepInDock}
        onchange={(event) => app.updateSettings({ keepInDock: event.currentTarget.checked })} />
    </label>
  {/if}
  <label class="field">
    默认金额口径
    <select value={view.settings.basis} onchange={(event) => changeBasis(event.currentTarget.value as AmountBasis)}>
      {#each Object.entries(basisLabels) as [value, label]}
        <option {value}>{label}</option>
      {/each}
    </select>
  </label>
  <label class="field">
    面板显示口径切换
    <input type="checkbox" checked={view.settings.showBasisTabs}
      onchange={(event) => app.updateSettings({ showBasisTabs: event.currentTarget.checked })} />
  </label>
  {#if view.settings.showBasisTabs}
    <div class="field">
      <span>显示的口径</span>
      <div class="basis-options">
        {#each Object.entries(basisLabels) as [value, label]}
          {@const basis = value as AmountBasis}
          <label><input type="checkbox" checked={view.settings.basisTabs.includes(basis)}
            disabled={basis === view.settings.basis}
            onchange={(event) => changeBasisTab(basis, event.currentTarget.checked)} /> {label}</label>
        {/each}
      </div>
    </div>
  {/if}
  <label class="field">
    面板里的累计数据
    <select
      value={view.settings.totalsDisplay}
      onchange={(e) => app.updateSettings({ totalsDisplay: e.currentTarget.value as TotalsDisplay })}
    >
      {#each Object.entries(totalsDisplayLabels) as [value, label] (value)}
        <option {value}>{label}</option>
      {/each}
    </select>
  </label>
  <label class="field">
    隐藏金额
    <input
      type="checkbox"
      checked={view.settings.blurred}
      disabled={privacyBusy}
      onchange={changeBlur}
    />
  </label>
  {#if view.unlockClockSupported}
    <label class="field">
      打开面板和主窗口前验证身份
      <select value={view.settings.unlockPolicy} disabled={privacyBusy} onchange={changeUnlockPolicy}>
        <option value="off">不验证</option>
        <option value="everyTime">每次打开都验证</option>
        <option value="after1Minute">距上次验证超过 1 分钟</option>
        <option value="after5Minutes">距上次验证超过 5 分钟</option>
        <option value="after15Minutes">距上次验证超过 15 分钟</option>
      </select>
    </label>
    <p class="caption secondary">使用 Touch ID 或系统登录密码。此设置不会隐藏菜单栏金额，也不会关闭已打开的窗口。</p>
    <label class="field">
      恢复显示金额前验证身份
      <input type="checkbox" checked={view.settings.unblurRequiresAuth}
        disabled={privacyBusy || (view.settings.blurred && view.settings.unblurRequiresAuth)}
        onchange={changeAuth} />
    </label>
    <label class="field">
      连接外接显示器或投影时自动隐藏金额
      <input type="checkbox" checked={view.settings.autoBlurOnExternalDisplay}
        onchange={(e) => app.updateSettings({ autoBlurOnExternalDisplay: e.currentTarget.checked })} />
    </label>
    <label class="field">
      屏幕解锁后自动隐藏金额
      <input type="checkbox" checked={view.settings.autoBlurOnScreenUnlock}
        onchange={(e) => app.updateSettings({ autoBlurOnScreenUnlock: e.currentTarget.checked })} />
    </label>
    <p class="caption secondary">默认关闭。外接显示器开启时，如已有多个显示器会立即隐藏；解锁隐藏只在薪跳运行并收到事件时生效。不能检测屏幕共享或录制。</p>
  {/if}
  {#if privacyActionError}<p class="caption warning" role="alert">{privacyActionError}</p>{/if}
  {#if view.captureSupported}
    <label class="field">
      尝试阻止捕获面板和主窗口
      <input type="checkbox" checked={view.settings.hideFromCapture} disabled={captureBusy} onchange={changeCapture} />
    </label>
    <p class="caption secondary">默认开启。系统和录屏软件可能不遵守此设置，菜单栏不受保护；共享屏幕时仍请隐藏金额或使用仅图标样式。</p>
    {#if captureError}<p class="caption warning" role="alert">{captureError}</p>{/if}
  {/if}
  {#if view.privacyError}<p class="caption warning" role="alert">{view.privacyError}</p>{/if}
  {#if app.error}<p class="caption warning" role="alert">{app.error}</p>{/if}
  {#if view.unlockClockSupported}
    <ShortcutSettings />
    <LoginItemSettings />
  {/if}
</section>
{/if}

<style>
  .card {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  h2 {
    font-size: 14px;
    margin-bottom: 4px;
  }


  .income {
    color: var(--income);
  }

  input[type="number"] {
    width: 72px;
  }
  .basis-options { display: flex; flex-wrap: wrap; gap: 10px; }
</style>
