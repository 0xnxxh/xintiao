<script lang="ts">
  import FormActions from "$lib/components/FormActions.svelte";
  import { focusHandoff } from "$lib/focus";
  import { app } from "$lib/app.svelte";
  import ConfirmAction from "$lib/components/ConfirmAction.svelte";
  import { formatMoney, parseMoneyInput } from "$lib/format";
  import type { Allowance, UserProfile } from "$lib/types";

  type Group = "oneTime" | "recurring" | "perDay";
  type Mode = Allowance["mode"];
  let { profile, year }: { profile: UserProfile; year: number } = $props();
  let editing = $state(false);
  let expected = $state<Allowance[] | null>(null);
  let original = $state<Allowance | null>(null);
  let name = $state("");
  let group = $state<Group>("oneTime");
  let mode = $state<Mode>("byMonth");
  let period = $state<1 | 3 | 6 | 12>(1);
  let taxable = $state(true);
  let excludeWeekends = $state(false);
  let excludeHolidays = $state(false);
  let amount = $state("");
  let fromMonth = $state(1);
  let toMonth = $state(12);
  let inputYear = $state(1);
  let amountsByYear = $state<Record<number, string[]>>({});
  let saving = $state(false);
  let notice = $state("");
  let error = $state("");
  const groupLabels: Record<Group, string> = { oneTime: "一次性", recurring: "周期性", perDay: "按实际天数" };
  const modeLabels: Record<Mode, string> = {
    monthly: "固定金额", perAttendedWorkday: "按出勤工作日", perTripDay: "按出差天数", byMonth: "逐月填写金额",
  };
  const validYear = $derived(Number.isInteger(inputYear) && inputYear >= 1 && inputYear <= 9999);

  function groupOf(item: Allowance): Group {
    if (item.category === "oneTime" || item.category === "recurring" || item.category === "perDay") return item.category;
    return item.mode === "perAttendedWorkday" || item.mode === "perTripDay" ? "perDay" : "recurring";
  }

  function begin(item: Allowance | null) {
    expected = structuredClone($state.snapshot(profile.allowances ?? null));
    original = item ? structuredClone($state.snapshot(item)) : null;
    name = item?.name ?? "";
    group = item ? groupOf(item) : "oneTime";
    mode = item?.mode ?? "byMonth";
    period = item?.period ?? 1;
    taxable = item?.taxable ?? true;
    excludeWeekends = item?.excludeWeekends ?? false;
    excludeHolidays = item?.excludeHolidays ?? false;
    amount = item?.amount ?? "";
    fromMonth = item?.fromMonth ?? 1;
    toMonth = item?.toMonth ?? 12;
    inputYear = year;
    const years: Record<number, string[]> = {};
    for (const entry of item?.monthAmounts ?? []) {
      years[entry.year] ??= Array(12).fill("");
      years[entry.year][entry.month - 1] = entry.amount;
    }
    years[year] ??= Array(12).fill("");
    amountsByYear = years;
    error = "";
    notice = "";
    editing = true;
  }

  function selectGroup(value: Group) {
    group = value;
    mode = value === "oneTime" ? "byMonth" : value === "recurring" ? "monthly" : "perTripDay";
  }

  function selectYear(value: number) {
    inputYear = value;
    if (Number.isInteger(value) && value >= 1 && value <= 9999) amountsByYear[value] ??= Array(12).fill("");
  }

  async function save() {
    if (saving || app.view?.settings.blurred) return;
    if (!name.trim() || Array.from(name.trim()).length > 30) {
      error = "请填写 1 至 30 个字符的补贴名称。";
      return;
    }
    let id: string;
    try { id = original?.id ?? crypto.randomUUID(); }
    catch { error = "无法生成项目标识，请检查系统环境。"; return; }
    const item: Allowance = { id, name: name.trim(), category: group, mode, taxable, fromMonth: 1, toMonth: 12 };
    if (mode === "byMonth") {
      if (!validYear) { error = "录入年份须在 1 至 9999 之间。"; return; }
      const entries: NonNullable<Allowance["monthAmounts"]> = [];
      for (const [yearText, texts] of Object.entries(amountsByYear)) {
        for (const [index, text] of texts.entries()) {
          if (!text.trim()) continue;
          const value = parseMoneyInput(text);
          if (!value) { error = `${yearText} 年 ${index + 1} 月的金额须为正数，最多两位小数。`; return; }
          entries.push({ year: Number(yearText), month: index + 1, amount: value });
        }
      }
      if (!entries.length) { error = "请至少填写一个月的金额。"; return; }
      item.monthAmounts = entries;
    } else {
      const value = parseMoneyInput(amount);
      if (!value || !Number.isInteger(fromMonth) || !Number.isInteger(toMonth)
        || fromMonth < 1 || toMonth > 12 || fromMonth > toMonth) {
        error = "请填写正数金额和有效的起止月份。";
        return;
      }
      item.amount = value;
      item.fromMonth = fromMonth;
      item.toMonth = toMonth;
      if (mode === "monthly") item.period = period;
      if (mode === "perTripDay") {
        item.excludeWeekends = excludeWeekends || undefined;
        item.excludeHolidays = excludeHolidays || undefined;
      }
    }
    const entries = (expected ?? []).filter((entry) => entry.id !== original?.id);
    entries.push(item);
    saving = true;
    error = "";
    const saved = await app.allowancesChanges($state.snapshot(expected), entries);
    saving = false;
    if (saved) { editing = false; notice = "已保存补贴，工资估算已更新。"; }
    else { error = app.error ?? "保存补贴失败。"; app.error = null; }
  }

  async function remove({ item, current }: { item: Allowance; current: Allowance[] | null }) {
    if (saving || app.view?.settings.blurred) return;
    saving = true;
    const saved = await app.allowancesChanges(current, (current ?? []).filter((entry) => entry.id !== item.id));
    saving = false;
    if (saved) { editing = false; error = ""; notice = "已删除补贴，工资估算已更新。"; }
    else { error = app.error ?? "删除补贴失败。"; app.error = null; }
  }
  const handoff = focusHandoff();
</script>

<section class="card allowances">
  <h2>补贴</h2>
  {#if app.view?.settings.blurred}
    <p class="secondary">恢复显示金额后可编辑补贴。未保存的输入会保留。</p>
  {:else}
    <p class="caption secondary">计税属性请以单位工资条为准，避免重复填写奖金或其他加减项。</p>
    {#if !profile.allowances?.length}<p class="secondary">暂无补贴。</p>{/if}
    {#each profile.allowances ?? [] as item (item.id)}
      <div class="record">
        <span>{item.name} · {groupLabels[groupOf(item)]} · {modeLabels[item.mode]} · {item.taxable ? "计税" : "不计税"}{item.amount ? ` · ¥ ${formatMoney(item.amount)}` : ` · ${item.monthAmounts?.length ?? 0} 个月`}</span>
        <span class="actions"><button disabled={saving} onclick={() => begin(item)}>编辑</button><ConfirmAction disabled={saving} message={`确定删除“${item.name}”？工资估算会重新计算。`} snapshot={() => ({ item: structuredClone($state.snapshot(item)), current: structuredClone($state.snapshot(profile.allowances ?? null)) })} onconfirm={remove} /></span>
      </div>
    {/each}
    {#if editing}
      <label class="field">类别
        <select value={group} onchange={(event) => selectGroup(event.currentTarget.value as Group)} {@attach handoff.enter}>
          {#each Object.entries(groupLabels) as [value, label]}<option {value}>{label}</option>{/each}
        </select>
      </label>
      <label class="field">名称 <input type="text" maxlength="30" bind:value={name} placeholder="例如搬家费、餐补" /></label>
      {#if group !== "oneTime"}
        <label class="field">计算方式
          <select bind:value={mode}>
            {#if group === "recurring"}<option value="monthly">固定金额</option><option value="byMonth">逐月填写金额</option>
            {:else}<option value="perAttendedWorkday">按出勤工作日</option><option value="perTripDay">按出差天数</option>{/if}
          </select>
        </label>
      {/if}
      {#if original && (group !== groupOf(original) || mode !== original.mode)}
        <p class="caption warning">保存后会替换原来的金额设置，请核对新设置。</p>
      {/if}
      {#if mode === "byMonth"}
        <label class="field">录入年份 <input type="number" min="1" max="9999" value={inputYear} onchange={(event) => selectYear(Number(event.currentTarget.value))} /></label>
        <p class="caption secondary">填写所选年份各月金额，没有的月份留空；其他年份的金额保留不变，不会每年重复。</p>
        {#if validYear && amountsByYear[inputYear]}
          <div class="months">
            {#each Array.from({ length: 12 }, (_, index) => index) as index}
              <label>{index + 1} 月 <input type="text" inputmode="decimal" aria-label={`${index + 1} 月金额`} bind:value={amountsByYear[inputYear][index]} /></label>
            {/each}
          </div>
        {/if}
      {:else}
        {#if mode === "monthly"}
          <label class="field">发放周期
            <select bind:value={period}><option value={1}>每月</option><option value={3}>每季度</option><option value={6}>每半年</option><option value={12}>每年</option></select>
          </label>
        {/if}
        <label class="field">{mode === "monthly" ? "每次发放金额" : mode === "perTripDay" ? "每个出差日金额" : "每个出勤工作日金额"}（元） <input type="text" inputmode="decimal" bind:value={amount} /></label>
        <label class="field">开始月份 <input type="number" min="1" max="12" bind:value={fromMonth} /></label>
        <label class="field">结束月份 <input type="number" min="1" max="12" bind:value={toMonth} /></label>
        {#if mode === "perTripDay"}
          <label class="field">周末不发补贴 <input type="checkbox" bind:checked={excludeWeekends} /></label>
          <label class="field">法定节假日及调休休息日不发补贴 <input type="checkbox" bind:checked={excludeHolidays} /></label>
          <p class="caption secondary">只计算日历中已记录的出差日期；周末包括调休补班的周六、周日。缺少节假日数据时会提示估算。</p>
        {:else if mode === "perAttendedWorkday"}
          <p class="caption secondary">按工作安排和节假日计算出勤，扣除全天请假的工作日；半天和小时请假仍算出勤。入职当月按整月统计。</p>
        {:else}
          <p class="caption secondary">从开始月份起按所选周期发放，每年重复。</p>
        {/if}
      {/if}
      <label class="field">计入税前收入并计税 <input type="checkbox" bind:checked={taxable} /></label>
      <p class="caption secondary">{taxable ? "计入当月税前收入和个税，不改变缴费基数。" : "不计税，直接加到到手现金；公司成本口径不含这类补贴。"}</p>
      <FormActions>{#snippet status()}{#if error}<p class="caption warning" role="alert">{error}</p>{/if}{/snippet}<button disabled={saving} onclick={() => (editing = false)}>取消</button><button class="primary" disabled={saving} onclick={save}>保存补贴</button></FormActions>
    {:else}
      <button disabled={saving} onclick={() => begin(null)} data-focus-fallback {@attach handoff.leave}>添加补贴</button>
    {/if}
    {#if notice}<p class="caption" role="status">{notice}</p>{/if}
    {#if error && !editing}<p class="caption warning" role="alert">{error}</p>{/if}
  {/if}
</section>

<style>
  .allowances { display: flex; flex-direction: column; gap: 8px; }
  .allowances > button { align-self: flex-start; }
  .record, .actions { display: flex; justify-content: space-between; align-items: center; gap: 8px; }
  .actions { justify-content: flex-end; }
  input[type="number"], input[type="text"] { width: 140px; }
  .months { display: grid; grid-template-columns: repeat(auto-fit, minmax(160px, 1fr)); gap: 8px; }
  .months label { display: flex; align-items: center; gap: 8px; white-space: nowrap; }
  .months input { min-width: 0; width: 100%; }
</style>
