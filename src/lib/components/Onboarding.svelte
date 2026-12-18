<script lang="ts">
  // 首次使用：只问城市和月薪，其余走默认值。
  import { app } from "$lib/app.svelte";
  import { parseMoneyInput, secondsToTime, timeToSeconds } from "$lib/format";
  import { menuBarStyleLabels } from "$lib/labels";
  import type { CustomCityPolicy, MenuBarStyle, UserProfile, WeekPattern } from "$lib/types";
  import BrandMark from "./BrandMark.svelte";
  import BackupRestore from "./BackupRestore.svelte";
  import WeekPatternFields from "./WeekPatternFields.svelte";
  import CustomCityFields from "./CustomCityFields.svelte";
  import CityPicker from "./CityPicker.svelte";

  let { windowChrome = false }: { windowChrome?: boolean } = $props();
  const view = $derived(app.view!);

  let step = $state(0);
  let cityID = $state("");
  let province = $state("");
  let cityName = $state("");
  let customPolicy = $state<CustomCityPolicy | null>(null);
  let salaryText = $state("");
  let start = $state(9 * 3600 + 1800);
  let end = $state(18 * 3600 + 1800);
  let pattern = $state<WeekPattern>({ doubleRest: {} });
  let saving = $state(false);
  let privacyBusy = $state(false);
  async function reveal() {
    privacyBusy = true;
    try { await app.updateSettings({ blurred: false }); }
    finally { privacyBusy = false; }
  }

  const salary = $derived(parseMoneyInput(salaryText));
  const blurred = $derived(view.settings.blurred);
  const titles = ["先填写你的薪资", "设定工作时间", "选择显示方式"];
  const descriptions = $derived([
    "选择城市并填写税前月薪，其余信息可稍后调整。",
    "按你的工作节奏计算收入，之后仍可修改。",
    view.isMacos ? "选择菜单栏展示的内容，注意保护薪资隐私。" : "从任务栏通知区域打开薪跳面板。",
  ]);

  /** 「下一步」不可用时说明还差什么。 */
  const blocker = $derived.by(() => {
    if (!cityID) return "请先选择工作城市";
    if (cityID === "custom" && !customPolicy) return "请完整填写自定义城市的缴费数据";
    if (salary) return null;
    if (blurred) return "请先恢复显示并填写月薪";
    return salaryText.trim() ? "月薪请填正数，最多两位小数" : "请填写税前月薪";
  });

  async function finish() {
    if (!salary) return;
    const year = Number(app.tick!.today.slice(0, 4));
    const profile: UserProfile = {
      cityID,
      customCityPolicy: cityID === "custom" ? $state.snapshot(customPolicy!) : undefined,
      monthlySalary: salary,
      startMonth: 1,
      startYear: year,
      lastAnnualReviewYear: year,
      insuranceOverrides: {},
      insuranceChoices: {},
      enabledOptionalItems: [],
      specialDeductions: [],
      schedule: { start, end, lunchStart: 12 * 3600, lunchEnd: 13 * 3600, lunchPaid: false },
      weekPattern: $state.snapshot(pattern),
      followsHolidays: true,
      dayOverrides: [],
      payday: 10,
    };
    saving = true;
    await app.saveProfile(profile);
    saving = false;
  }

  function next() {
    if (step < 2) step += 1;
    else void finish();
  }
</script>

<form
  class="onboarding"
  class:window-chrome={windowChrome}
  onsubmit={(event) => {
    event.preventDefault();
    if (!blocker) next();
  }}
>
  <header>
    <BrandMark size={32} />
    <h1>薪跳</h1>
    <span class="caption secondary digits">{step + 1} / 3</span>
  </header>
  <div class="progress" role="img" aria-label={`设置进度，第 ${step + 1} 步，共 3 步`}>
    {#each [0, 1, 2] as index (index)}
      <span class:done={index <= step}></span>
    {/each}
  </div>
  <div aria-live="polite">
    <h2>{titles[step]}</h2>
    <p class="secondary">{descriptions[step]}</p>
  </div>

  <div class="card fields">
    {#if step === 0}
      <CityPicker bind:value={cityID} bind:province bind:cityName cities={view.cities} onselect={(city) => {
        if (city.id !== cityID || city.name !== cityName || city.province !== province) customPolicy = null;
      }} />
      {#if cityID === "custom"}
        {#key `${province}-${cityName}`}
          <CustomCityFields bind:value={customPolicy} {province} {cityName} year={Number(app.tick!.today.slice(0, 4))} />
        {/key}
      {/if}
      {#if blurred}
        <p class="secondary">金额已隐藏，恢复显示后可填写月薪。</p>
        <button type="button" disabled={privacyBusy} onclick={reveal}>恢复显示</button>
      {:else}
        <label class="field">
          税前月薪（元）
          <input bind:value={salaryText} inputmode="decimal" placeholder="例如 30000" autocomplete="off" />
        </label>
      {/if}
    {:else if step === 1}
      <label class="field">
        上班时间
        <input
          type="time"
          value={secondsToTime(start)}
          onchange={(e) => (start = timeToSeconds(e.currentTarget.value) ?? start)}
        />
      </label>
      <label class="field">
        下班时间
        <input
          type="time"
          value={secondsToTime(end)}
          onchange={(e) => (end = timeToSeconds(e.currentTarget.value) ?? end)}
        />
      </label>
      <WeekPatternFields bind:pattern today={app.tick!.today} />
      <p class="caption secondary">午休默认 12:00–13:00，不计入带薪时长；可稍后在设置里修改。</p>
    {:else if view.isMacos}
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
      <p class="caption secondary">「进度」和「仅图标」不会在菜单栏暴露金额。</p>
    {:else}
      <p>点击任务栏通知区域的薪跳图标，查看实时收入。</p>
      <p class="caption secondary">如果没有看到图标，可点击任务栏右侧的「显示隐藏的图标」。</p>
    {/if}
  </div>

  {#if step === 0}<BackupRestore />{/if}

  {#if blocker}
    <p class="caption blocker" role="status">{blocker}</p>
  {/if}
  {#if app.error}
    <p class="caption warning" role="alert">{app.error}</p>
  {/if}
  <footer>
    {#if step > 0}
      <button type="button" onclick={() => (step -= 1)}>上一步</button>
    {/if}
    <span class="caption secondary">数据只保存在这台设备上</span>
    <button type="submit" class="primary" disabled={blocker !== null || saving}>
      {step < 2 ? "下一步" : "开始使用"}
    </button>
  </footer>
</form>

<style>
  .onboarding {
    display: flex;
    flex-direction: column;
    gap: 18px;
    width: min(480px, 100%);
    margin: 0 auto;
    padding: 36px 24px 24px;
  }
  .onboarding.window-chrome { padding-top: 72px; }

  header {
    display: flex;
    align-items: center;
    gap: 10px;
  }

  h1 {
    font-size: 15px;
    flex: 1;
  }

  h2 {
    font-size: 20px;
    margin-bottom: 6px;
  }

  .progress {
    display: flex;
    gap: 6px;
  }

  .progress span {
    flex: 1;
    height: 3px;
    border-radius: 2px;
    background: color-mix(in srgb, var(--brand) 15%, transparent);
  }

  .progress span.done {
    background: var(--brand);
  }

  .fields {
    display: flex;
    flex-direction: column;
    gap: 8px;
    min-height: 220px;
  }

  .blocker {
    color: var(--income);
    text-align: right;
  }

  footer {
    display: flex;
    align-items: center;
    gap: 10px;
  }

  footer .primary {
    margin-left: auto;
  }
</style>
