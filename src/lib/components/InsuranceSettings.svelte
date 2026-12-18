<script lang="ts">
  import FormActions from "$lib/components/FormActions.svelte";
  import { useModal } from "$lib/modal";
  import { app } from "$lib/app.svelte";
  import { insurancePolicy } from "$lib/api";
  import { formatMoney, parseMoneyInput, parsePercentRate, rateToPercent } from "$lib/format";
  import { baseRangeWarning, compareDecimal, formatBaseRange } from "$lib/insurance-range";
  import type { InsuranceOverride, InsurancePolicyItem, InsurancePolicyView, InsuranceSnapshot, UserProfile } from "$lib/types";

  type ItemDraft = { base: string; employeePercent: string; employerPercent: string; clampBase: boolean; reset: boolean };
  let { profile, today }: { profile: UserProfile; today: string } = $props();
  let policy = $state<InsurancePolicyView | null>(null);
  let policyError = $state("");
  let loading = $state(false);
  let editing = $state(false);
  let expected = $state<InsuranceSnapshot | null>(null);
  let choices = $state<Record<string, string>>({});
  let enabled = $state<string[]>([]);
  let drafts = $state<Record<string, ItemDraft>>({});
  let saving = $state(false);
  let notice = $state("");
  let error = $state("");

  const groups = $derived.by(() => {
    const result = new Map<string, InsurancePolicyItem[]>();
    for (const item of policy?.items ?? []) {
      if (item.choiceGroup) result.set(item.choiceGroup, [...(result.get(item.choiceGroup) ?? []), item]);
    }
    return [...result.entries()];
  });
  const staleCity = $derived(!!expected && expected.cityId !== profile.cityID);
  const policyKey = $derived(JSON.stringify([
    profile.cityID, profile.monthlySalary, profile.salaryChanges, profile.socialBase, profile.housingBase, today,
  ]));

  $effect(() => {
    const [city] = JSON.parse(policyKey) as [string];
    let cancelled = false;
    loading = true;
    policyError = "";
    policy = null;
    insurancePolicy().then((result) => {
      if (cancelled) return;
      if (result.cityId !== city) {
        policyError = "城市已变化，请重新打开缴费设置。";
        return;
      }
      policy = result;
    }).catch((reason) => {
      if (!cancelled) policyError = `读取缴费政策失败：${reason}`;
    }).finally(() => {
      if (!cancelled) loading = false;
    });
    return () => { cancelled = true; };
  });

  function snapshot(): InsuranceSnapshot {
    return {
      cityId: profile.cityID,
      monthlySalary: profile.monthlySalary,
      salaryChanges: structuredClone($state.snapshot(profile.salaryChanges ?? null)),
      socialBase: profile.socialBase ?? null,
      housingBase: profile.housingBase ?? null,
      overrides: structuredClone($state.snapshot(profile.insuranceOverrides)),
      choices: structuredClone($state.snapshot(profile.insuranceChoices)),
      enabledOptional: [...$state.snapshot(profile.enabledOptionalItems)],
    };
  }

  function begin() {
    if (!policy || policy.cityId !== profile.cityID) return;
    expected = snapshot();
    choices = { ...expected.choices };
    enabled = [...expected.enabledOptional];
    drafts = Object.fromEntries(policy.items.map((item) => {
      const current = expected!.overrides[item.id];
      return [item.id, {
        base: current?.base ?? "",
        employeePercent: current?.employeeRate === undefined ? "" : rateToPercent(current.employeeRate),
        employerPercent: current?.employerRate === undefined ? "" : rateToPercent(current.employerRate),
        clampBase: current?.clampBase ?? true,
        reset: false,
      }];
    }));
    notice = "";
    error = "";
    editing = true;
  }

  function active(item: InsurancePolicyItem, selectedChoices: Record<string, string>, selectedEnabled: string[]): boolean {
    if (item.optional && !selectedEnabled.includes(item.id)) return false;
    if (!item.choiceGroup) return true;
    const first = policy?.items.find((option) => option.choiceGroup === item.choiceGroup);
    return (selectedChoices[item.choiceGroup] ?? first?.id) === item.id;
  }

  function setOptional(id: string, selected: boolean) {
    enabled = selected ? [...new Set([...enabled, id])] : enabled.filter((item) => item !== id);
  }

  function restore(id: string) {
    drafts[id] = { base: "", employeePercent: "", employerPercent: "", clampBase: true, reset: true };
  }

  function stepPercent(item: InsurancePolicyItem, field: "employeePercent" | "employerPercent", direction: 1 | -1) {
    const itemDraft = drafts[item.id];
    const employeeRate = itemDraft.employeePercent.trim() ? parsePercentRate(itemDraft.employeePercent.trim()) : item.employeeRate;
    const fallback = field === "employeePercent" ? item.employeeRate
      : item.employerMatchesEmployee ? employeeRate : item.employerRate;
    const text = itemDraft[field].trim() || (fallback === null ? "0" : rateToPercent(fallback));
    if (parsePercentRate(text) === null) return;
    const [whole, fraction = ""] = text.split(".");
    const factor = 10n ** BigInt(fraction.length);
    const value = BigInt(whole) * factor + BigInt(fraction || "0");
    const next = [0n, value + BigInt(direction) * factor, 100n * factor].sort((first, second) => first < second ? -1 : first > second ? 1 : 0)[1];
    const tail = fraction.length ? (next % factor).toString().padStart(fraction.length, "0").replace(/0+$/, "") : "";
    itemDraft[field] = `${next / factor}${tail ? `.${tail}` : ""}`;
    itemDraft.reset = false;
  }

  function rateOutsideRange(item: InsurancePolicyItem, percent: string): boolean {
    const value = parsePercentRate(percent.trim());
    const range = item.employeeRateRange;
    return value !== null && range !== null && (compareDecimal(value, range.min) < 0 || compareDecimal(value, range.max) > 0);
  }

  function baseWarning(item: InsurancePolicyItem, itemDraft: ItemDraft): string | null {
    return baseRangeWarning(itemDraft.base, item.baseMin, item.baseMax, item.noBaseClamp, itemDraft.clampBase);
  }

  function describe(item: InsurancePolicyItem, override: InsuranceOverride | undefined): string {
    const employee = override?.employeeRate ?? item.employeeRate;
    const employer = override?.employerRate ?? (item.employerMatchesEmployee ? employee : item.employerRate);
    const base = override?.base ? `自定义基数 ¥ ${formatMoney(override.base)}${override.clampBase ? "（按上下限截断）" : "（不截断）"}` : "基数沿用申报基数";
    return `${base} · 个人 ${employee === null || employee === undefined ? "待政策" : `${rateToPercent(employee)}%`} · 单位 ${employer === null || employer === undefined ? "待政策" : `${rateToPercent(employer)}%`}${override ? " · 已自定义" : ""}`;
  }

  async function save() {
    if (!policy || !expected || staleCity || saving || app.view?.settings.blurred) return;
    const updated = structuredClone($state.snapshot(expected));
    updated.choices = structuredClone($state.snapshot(choices));
    updated.enabledOptional = [...$state.snapshot(enabled)];
    for (const item of policy.items) {
      const itemDraft = drafts[item.id];
      const base = itemDraft.base.trim() ? parseMoneyInput(itemDraft.base) : undefined;
      const employeeRate = itemDraft.employeePercent.trim() ? parsePercentRate(itemDraft.employeePercent.trim()) : undefined;
      const employerRate = itemDraft.employerPercent.trim() ? parsePercentRate(itemDraft.employerPercent.trim()) : undefined;
      if (base === null || employeeRate === null || employerRate === null) {
        error = `${item.name}的基数须为正数且最多两位小数，比例须为 0% 至 100%。`;
        return;
      }
      if (itemDraft.reset && base === undefined && employeeRate === undefined && employerRate === undefined) {
        delete updated.overrides[item.id];
      } else if (base !== undefined || employeeRate !== undefined || employerRate !== undefined || expected.overrides[item.id]) {
        updated.overrides[item.id] = { base, clampBase: itemDraft.clampBase, employeeRate, employerRate };
      }
    }
    saving = true;
    error = "";
    const saved = await app.insuranceChanges($state.snapshot(expected), updated);
    saving = false;
    if (saved) {
      editing = false;
      notice = "已保存缴费设置，工资估算已更新。";
      modal?.close();
    } else {
      error = app.error ?? "保存缴费设置失败。";
      app.error = null;
    }
  }
  const modal = useModal();
</script>

<section class="card insurance">
  <h2>五险一金项目</h2>
  {#if app.view?.settings.blurred}
    <p class="secondary">恢复显示金额后可查看和编辑缴费项目。未保存的输入会保留。</p>
  {:else}
    <p class="caption secondary">当前按 {profile.cityID === policy?.cityId ? policy.cityName : "已保存城市"} 的数据计算；更换城市后请先保存城市，再核对缴费设置。</p>
    {#if loading}<p class="secondary">正在读取缴费政策…</p>{/if}
    {#if policyError}<p class="warning" role="alert">{policyError}</p>{/if}
    {#if staleCity}<p class="warning" role="alert">城市已变化，请取消本次编辑并重新打开。</p>{/if}
    {#if policy && !staleCity}
      <p class="caption secondary">使用参考值估算，可按实际缴纳情况调整。</p>
      {#if editing}
        {#each groups as [group, items] (group)}
          <label class="field">{items[0].name}所在方案
            <select value={choices[group] ?? items[0].id} onchange={(event) => (choices[group] = event.currentTarget.value)}>
              {#each items as item (item.id)}<option value={item.id}>{item.name}</option>{/each}
            </select>
          </label>
        {/each}
        {#each policy.items.filter((item) => item.optional) as item (item.id)}
          <label class="field">参加{item.name}
            <input type="checkbox" checked={enabled.includes(item.id)} onchange={(event) => setOptional(item.id, event.currentTarget.checked)} />
          </label>
        {/each}
      {/if}
      {#each policy.items as item (item.id)}
        {#if active(item, editing ? choices : profile.insuranceChoices, editing ? enabled : profile.enabledOptionalItems)}
          <details class="item">
            <summary>{item.name}{#if editing ? !!expected?.overrides[item.id] : !!profile.insuranceOverrides[item.id]} · 已自定义{/if}</summary>
            {#if !item.effectiveFrom}
              <p class="caption warning">当天没有已收录的缴费政策，无法确定默认值。</p>
            {:else}
              <p class="caption secondary">{editing ? "已保存：" : ""}{describe(item, editing ? expected?.overrides[item.id] : profile.insuranceOverrides[item.id])}</p>
              <p class="caption secondary">参考：{formatBaseRange(item.baseMin!, item.baseMax, item.noBaseClamp)}。</p>
              {#if item.employerBase || item.employerBaseMin}
                <p class="caption secondary">单位{item.employerBase ? `申报基数 ¥ ${formatMoney(item.employerBase)}` : "沿用共同申报基数"}{item.employerBaseMin && item.employerBaseMax ? `，基数范围 ¥ ${formatMoney(item.employerBaseMin)} – ¥ ${formatMoney(item.employerBaseMax)}` : ""}；单位独立申报基数优先于这里的共同基数覆盖。</p>
              {/if}
              {#if item.employeeFixed || item.employerFixed}
                <p class="caption secondary">比例之外的政策固定金额：个人 ¥ {formatMoney(item.employeeFixed ?? "0")}，单位 ¥ {formatMoney(item.employerFixed ?? "0")}。</p>
              {/if}
              {#if item.annualFixedMonth}
                <p class="caption secondary">每年 {item.annualFixedMonth} 月的固定费用：个人 ¥ {formatMoney(item.employeeAnnualFixed ?? "0")}，单位 ¥ {formatMoney(item.employerAnnualFixed ?? "0")}。</p>
              {/if}
              {#if item.employeeRateRange}
                <p class="caption secondary">个人比例参考范围 {rateToPercent(item.employeeRateRange.min)}% – {rateToPercent(item.employeeRateRange.max)}%。超出范围可保存，请核对单位实际缴纳情况。</p>
              {/if}
              {#if !editing && item.employeeRateRange && profile.insuranceOverrides[item.id]?.employeeRate
                && rateOutsideRange(item, rateToPercent(profile.insuranceOverrides[item.id].employeeRate!))}
                <p class="caption warning">已保存的个人比例超出当地常规范围，请核对。</p>
              {/if}
            {/if}
            {#if editing && drafts[item.id]}
              <div class="fields">
                <label class="field">自定义共同缴费基数（元，留空沿用申报基数）
                  <input type="text" inputmode="decimal" bind:value={drafts[item.id].base} oninput={() => (drafts[item.id].reset = false)} />
                </label>
                <label class="field">自定义基数按当地上下限截断
                  <input type="checkbox" bind:checked={drafts[item.id].clampBase} disabled={!drafts[item.id].base.trim()} />
                </label>
                {#if baseWarning(item, drafts[item.id])}<p class="caption warning">{baseWarning(item, drafts[item.id])}</p>{/if}
                <div class="actions">
                  <button type="button" disabled={!item.baseMin || item.noBaseClamp} onclick={() => { drafts[item.id].base = item.baseMin ?? ""; drafts[item.id].clampBase = true; drafts[item.id].reset = false; }}>按当前最低基数</button>
                  <button type="button" onclick={() => { drafts[item.id].base = policy!.salary; drafts[item.id].clampBase = false; drafts[item.id].reset = false; }}>按当前月薪全额</button>
                </div>
                <p class="caption secondary">快捷选择会保存当前金额，日后政策或月薪变化时不会自动更新。</p>
                <label class="field">个人比例（%，留空使用默认值）
                  <span class="stepper">
                    <button type="button" aria-label={`减少${item.name}个人比例`} onclick={() => stepPercent(item, "employeePercent", -1)}>−</button>
                    <input type="text" inputmode="decimal" bind:value={drafts[item.id].employeePercent} oninput={() => (drafts[item.id].reset = false)} />
                    <button type="button" aria-label={`增加${item.name}个人比例`} onclick={() => stepPercent(item, "employeePercent", 1)}>+</button>
                  </span>
                </label>
                {#if item.employeeRateRange && drafts[item.id].employeePercent && rateOutsideRange(item, drafts[item.id].employeePercent)}
                  <p class="caption warning">个人比例超出当地常规范围，仍可保存。</p>
                {/if}
                <label class="field">单位比例（%，留空使用{item.employerMatchesEmployee ? "个人比例" : "默认值"}）
                  <span class="stepper">
                    <button type="button" aria-label={`减少${item.name}单位比例`} onclick={() => stepPercent(item, "employerPercent", -1)}>−</button>
                    <input type="text" inputmode="decimal" bind:value={drafts[item.id].employerPercent} oninput={() => (drafts[item.id].reset = false)} />
                    <button type="button" aria-label={`增加${item.name}单位比例`} onclick={() => stepPercent(item, "employerPercent", 1)}>+</button>
                  </span>
                </label>
                <button type="button" onclick={() => restore(item.id)}>恢复此项目默认</button>
              </div>
            {/if}
          </details>
        {/if}
      {/each}
      <FormActions>
        {#snippet status()}{#if error && editing}<p class="caption warning" role="alert">{error}</p>{/if}{/snippet}
        {#if editing}
          <button disabled={saving} onclick={() => (editing = false)}>取消</button><button class="primary" disabled={saving} onclick={save}>保存缴费设置</button>
        {:else}
          <button disabled={loading} onclick={begin}>编辑缴费项目</button>
        {/if}
      </FormActions>
    {:else if editing}
      <button onclick={() => (editing = false)}>取消编辑</button>
    {/if}
    {#if notice}<p class="caption" role="status">{notice}</p>{/if}
    {#if error && !editing}<p class="caption warning" role="alert">{error}</p>{/if}
  {/if}
</section>

<style>
  .insurance, .fields { display: flex; flex-direction: column; gap: 8px; }
  .insurance > button { align-self: flex-start; }
  .item { border-top: 1px solid var(--border); padding-top: 6px; }
  summary { cursor: pointer; font-weight: 600; }
  .fields { padding: 8px 0; }
  .fields input[type="text"] { width: 140px; }
  .stepper, .actions { display: flex; align-items: center; gap: 6px; }
  .stepper input { width: 90px !important; }
  .actions { justify-content: flex-end; flex-wrap: wrap; }
</style>
