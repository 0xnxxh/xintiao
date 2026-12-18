<script lang="ts">
  import { untrack } from "svelte";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { parseMoneyInput, parsePercentRate, rateToPercent } from "$lib/format";
  import { baseReferencesForCity, referenceCoversPeriod, type ProvinceBaseReference } from "$lib/province-policy";
  import type { CustomCityItem, CustomCityKind, CustomCityPolicy, CustomCityVersion } from "$lib/types";

  let { value = $bindable(null), year, province = "", cityName }: { value: CustomCityPolicy | null; year: number; province?: string; cityName: string } = $props();
  const kinds: { kind: CustomCityKind; name: string }[] = [
    { kind: "pension", name: "养老保险" }, { kind: "medical", name: "医疗保险" },
    { kind: "unemployment", name: "失业保险" }, { kind: "injury", name: "工伤保险" },
    { kind: "maternity", name: "生育保险" }, { kind: "housingFund", name: "住房公积金" },
  ];
  type ItemDraft = Omit<CustomCityItem, "employeeRate" | "employerRate" | "rounding" | "employerBase" | "employerBaseMin" | "employerBaseMax" | "annualFixedMonth" | "employeeAnnualFixed" | "employerAnnualFixed"> & {
    employeePercent: string; employerPercent: string; rounding: CustomCityItem["rounding"] | "";
    employerBase: string; employerBaseMin: string; employerBaseMax: string;
    annualFixedMonth: string; employeeAnnualFixed: string; employerAnnualFixed: string;
  };
  type VersionDraft = Omit<CustomCityVersion, "items"> & { items: ItemDraft[] };
  const emptyItem = (kind: CustomCityKind): ItemDraft => ({
    kind, baseMin: "", baseMax: "", noBaseClamp: false, employeePercent: "", employerPercent: "",
    employeeFixed: "", employerFixed: "", rounding: "", employerBase: "", employerBaseMin: "", employerBaseMax: "",
    annualFixedMonth: "", employeeAnnualFixed: "", employerAnnualFixed: "",
  });
  const emptyVersion = (): VersionDraft => ({
    effectiveFrom: "", effectiveTo: "", exemptBaseCap: "", minimumWage: "",
    items: kinds.map(({ kind }) => emptyItem(kind)),
  });
  const fromVersion = (version: CustomCityVersion): VersionDraft => ({
    ...version, items: kinds.map(({ kind }) => {
      const item = version.items.find((candidate) => candidate.kind === kind);
      return item ? {
        kind, baseMin: item.baseMin, baseMax: item.baseMax, noBaseClamp: item.noBaseClamp ?? false,
        employeePercent: rateToPercent(item.employeeRate), employerPercent: rateToPercent(item.employerRate),
        employeeFixed: item.employeeFixed, employerFixed: item.employerFixed, rounding: item.rounding,
        employerBase: item.employerBase ?? "", employerBaseMin: item.employerBaseMin ?? "", employerBaseMax: item.employerBaseMax ?? "",
        annualFixedMonth: item.annualFixedMonth?.toString() ?? "", employeeAnnualFixed: item.employeeAnnualFixed ?? "", employerAnnualFixed: item.employerAnnualFixed ?? "",
      } : emptyItem(kind);
    }),
  });
  let rent = $state(untrack(() => value?.rentDeduction ?? ""));
  let versions = $state<VersionDraft[]>(untrack(() => value?.versions.map(fromVersion) ?? [emptyVersion()]));
  let linkError = $state("");
  const references = $derived(baseReferencesForCity(province, cityName).filter((reference) => reference.year === year));

  function applyReference(version: VersionDraft, reference: ProvinceBaseReference) {
    for (const item of version.items.filter((entry) => reference.kinds.includes(entry.kind) && !entry.noBaseClamp)) {
      if (!item.baseMin.trim()) item.baseMin = reference.baseMin;
      if (!item.baseMax.trim()) item.baseMax = reference.baseMax;
    }
    sync();
  }

  async function openReference(reference: ProvinceBaseReference) {
    try { await openUrl(reference.url); linkError = ""; }
    catch (error) { linkError = `无法打开政策来源：${error}`; }
  }

  function amount(text: string): string | null {
    const clean = text.trim().replaceAll(",", "");
    return /^0+(?:\.0{1,2})?$/.test(clean) ? "0" : parseMoneyInput(clean);
  }

  function sync() {
    const result: CustomCityVersion[] = [];
    for (const version of versions) {
      const exemptBaseCap = parseMoneyInput(version.exemptBaseCap);
      const minimumWage = parseMoneyInput(version.minimumWage);
      if (!version.effectiveFrom || !version.effectiveTo || version.effectiveFrom > version.effectiveTo || !exemptBaseCap || !minimumWage) {
        value = null;
        return;
      }
      const items: CustomCityItem[] = [];
      for (const item of version.items) {
        const baseMin = item.noBaseClamp ? "0" : amount(item.baseMin), baseMax = item.noBaseClamp ? "0" : amount(item.baseMax);
        const employeeFixed = amount(item.employeeFixed), employerFixed = amount(item.employerFixed);
        const employeeRate = parsePercentRate(item.employeePercent.trim()), employerRate = parsePercentRate(item.employerPercent.trim());
        const employerBase = item.employerBase.trim() ? parseMoneyInput(item.employerBase) : undefined;
        const employerBaseMin = item.employerBaseMin.trim() ? amount(item.employerBaseMin) : undefined;
        const employerBaseMax = item.employerBaseMax.trim() ? amount(item.employerBaseMax) : undefined;
        const hasAnnual = !!(item.annualFixedMonth || item.employeeAnnualFixed.trim() || item.employerAnnualFixed.trim());
        const employeeAnnualFixed = hasAnnual ? amount(item.employeeAnnualFixed) : undefined;
        const employerAnnualFixed = hasAnnual ? amount(item.employerAnnualFixed) : undefined;
        const annualFixedMonth = hasAnnual && item.annualFixedMonth ? Number(item.annualFixedMonth) : undefined;
        if (baseMin === null || baseMax === null || employeeFixed === null || employerFixed === null || employeeRate === null || employerRate === null || !item.rounding
          || employerBase === null || employerBaseMin === null || employerBaseMax === null || (employerBaseMin === undefined) !== (employerBaseMax === undefined)
          || (item.noBaseClamp && employerBaseMin !== undefined)
          || (hasAnnual && (!annualFixedMonth || employeeAnnualFixed === null || employerAnnualFixed === null))) {
          value = null;
          return;
        }
        items.push({ kind: item.kind, baseMin, baseMax, noBaseClamp: item.noBaseClamp, employeeRate, employerRate, employeeFixed, employerFixed, rounding: item.rounding,
          employerBase, employerBaseMin, employerBaseMax, annualFixedMonth, employeeAnnualFixed: employeeAnnualFixed ?? undefined, employerAnnualFixed: employerAnnualFixed ?? undefined });
      }
      result.push({ effectiveFrom: version.effectiveFrom, effectiveTo: version.effectiveTo, exemptBaseCap, minimumWage, items });
    }
    value = cityName.trim() && rent && result.length ? { name: cityName.trim(), province: province || null, rentDeduction: rent, versions: result } : null;
  }
</script>

<div class="custom-city" oninput={sync} onchange={sync}>
  <p class="caption warning">以下数据由你填写，未经官方核验。请按当地政策和单位实际缴纳情况填写；不缴纳的比例或固定额请填 0。</p>
  <label class="field">住房租金专项附加扣除（元/月）
    <select bind:value={rent}><option value="">请选择当地标准</option><option value="800">800</option><option value="1100">1100</option><option value="1500">1500</option></select>
  </label>
  {#each versions as version, index (version)}
    <details open>
      <summary>缴费标准 {index + 1} · {version.effectiveFrom} 至 {version.effectiveTo}</summary>
      <div class="fields">
        <label class="field">生效日期 <input type="date" bind:value={version.effectiveFrom} /></label>
        <label class="field">截止日期（含当日） <input type="date" bind:value={version.effectiveTo} /></label>
        {#each references.filter((reference) => version.effectiveFrom.startsWith(`${reference.year}-`) && version.effectiveTo.startsWith(`${reference.year}-`) && (referenceCoversPeriod(reference, version.effectiveFrom, version.effectiveTo) || !reference.effectiveFrom || !reference.effectiveTo)) as reference (reference.title)}
          <div class="reference">
            <p class="caption">{reference.title}：¥ {reference.baseMin}–{reference.baseMax}。仅供参考；请核对适用时间和个人、单位各自的规定。</p>
            <div class="actions">
              {#if referenceCoversPeriod(reference, version.effectiveFrom, version.effectiveTo)}
                <button type="button" onclick={() => applyReference(version, reference)}>填入空白基数</button>
              {:else}
                <span class="caption warning">适用起止时间未核实，仅可查看原文。</span>
              {/if}
              <button type="button" onclick={() => openReference(reference)}>查看原文</button>
            </div>
          </div>
        {/each}
        <label class="field">公积金免税基数上限（元） <input inputmode="decimal" bind:value={version.exemptBaseCap} /></label>
        <label class="field">最低月工资（元） <input inputmode="decimal" bind:value={version.minimumWage} /></label>
        {#each version.items as item (item.kind)}
          <details class="item">
            <summary>{kinds.find((entry) => entry.kind === item.kind)?.name}</summary>
            <div class="fields">
              <label class="field">当地不设置基数上下限 <input type="checkbox" bind:checked={item.noBaseClamp} onchange={(event) => {
                if (event.currentTarget.checked) {
                  item.employerBaseMin = "";
                  item.employerBaseMax = "";
                }
                if (!event.currentTarget.checked && item.baseMin === "0" && item.baseMax === "0") {
                  item.baseMin = "";
                  item.baseMax = "";
                }
              }} /></label>
              {#if !item.noBaseClamp}
                <label class="field">基数下限（元） <input inputmode="decimal" bind:value={item.baseMin} /></label>
                <label class="field">基数上限（元） <input inputmode="decimal" bind:value={item.baseMax} /></label>
              {/if}
              <label class="field">个人比例（%） <input inputmode="decimal" bind:value={item.employeePercent} /></label>
              <label class="field">单位比例（%） <input inputmode="decimal" bind:value={item.employerPercent} /></label>
              <label class="field">个人固定额（元/月） <input inputmode="decimal" bind:value={item.employeeFixed} /></label>
              <label class="field">单位固定额（元/月） <input inputmode="decimal" bind:value={item.employerFixed} /></label>
              <details>
                <summary>单位独立基数和年度费用</summary>
                <div class="fields">
                  <label class="field">单位申报基数（元，留空沿用个人申报基数） <input inputmode="decimal" bind:value={item.employerBase} /></label>
                  {#if !item.noBaseClamp}
                    <label class="field">单位基数下限（元，留空沿用个人范围） <input inputmode="decimal" bind:value={item.employerBaseMin} /></label>
                    <label class="field">单位基数上限（元，留空沿用个人范围） <input inputmode="decimal" bind:value={item.employerBaseMax} /></label>
                  {/if}
                  <label class="field">年度费用缴纳月份
                    <select bind:value={item.annualFixedMonth} onchange={(event) => { if (!event.currentTarget.value) { item.employeeAnnualFixed = ""; item.employerAnnualFixed = ""; } }}><option value="">不设置</option>{#each Array.from({ length: 12 }, (_, index) => index + 1) as month}<option value={String(month)}>{month} 月</option>{/each}</select>
                  </label>
                  {#if item.annualFixedMonth}
                    <label class="field">个人年度固定额（元） <input inputmode="decimal" bind:value={item.employeeAnnualFixed} /></label>
                    <label class="field">单位年度固定额（元） <input inputmode="decimal" bind:value={item.employerAnnualFixed} /></label>
                  {/if}
                </div>
              </details>
              <label class="field">比例金额四舍五入到
                <select bind:value={item.rounding}><option value="">请选择</option><option value="fen">分</option><option value="jiao">角</option><option value="yuan">元</option></select>
              </label>
            </div>
          </details>
        {/each}
        {#if versions.length > 1}<button type="button" onclick={() => { versions.splice(index, 1); sync(); }}>删除此时段</button>{/if}
      </div>
    </details>
  {/each}
  <button type="button" onclick={() => { versions.push(emptyVersion()); sync(); }}>添加缴费时段</button>
  {#if linkError}<p class="caption warning" role="alert">{linkError}</p>{/if}
  <p class="caption secondary">{year} 年推算需要覆盖在职月份至年底。时段按整月填写；年中标准变化时请分别添加。年度费用仅在所选月份计入；各时段的单位独立申报基数优先于五险一金设置里的共同基数。非标准险种及税前扣除边界请以实际申报为准。</p>
</div>

<style>
  .custom-city, .fields { display: flex; flex-direction: column; gap: 10px; }
  details { border: 1px solid var(--border); border-radius: 10px; padding: 10px; }
  summary { cursor: pointer; font-weight: 600; }
  details[open] > .fields { margin-top: 12px; }
  button { align-self: flex-start; }
  .reference { display: flex; flex-direction: column; gap: 6px; }
  .actions { display: flex; gap: 6px; flex-wrap: wrap; }
</style>
