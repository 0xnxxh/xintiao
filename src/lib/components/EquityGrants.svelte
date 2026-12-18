<script lang="ts">
  import { focusHandoff } from "$lib/focus";
  import { app } from "$lib/app.svelte";
  import ConfirmAction from "$lib/components/ConfirmAction.svelte";
  import { formatMoney } from "$lib/format";
  import type { EquityGrant, UserProfile } from "$lib/types";

  type Draft = { id: string; date: string; shares: string; value: string; estimated: boolean };
  let { profile, year }: { profile: UserProfile; year: number } = $props();
  let editing = $state(false);
  let expected = $state<EquityGrant[] | null>(null);
  let original = $state<EquityGrant | null>(null);
  let name = $state("");
  let source = $state<EquityGrant["source"]>("onboarding");
  let totalShares = $state("");
  let method = $state<EquityGrant["taxMethod"]>("integrated");
  let confirmed = $state(false);
  let drafts = $state<Draft[]>([]);
  let saving = $state(false);
  let notice = $state("");
  let error = $state("");

  function addTranche() {
    try { drafts.push({ id: crypto.randomUUID(), date: `${year}-01-01`, shares: "", value: "", estimated: true }); }
    catch { error = "无法生成归属批次标识，请检查系统环境。"; }
  }

  function begin(grant: EquityGrant | null) {
    expected = structuredClone($state.snapshot(profile.equityGrants ?? null));
    original = grant ? structuredClone($state.snapshot(grant)) : null;
    name = grant?.name ?? "";
    source = grant?.source ?? "onboarding";
    totalShares = grant?.totalShares ?? "";
    method = grant?.taxMethod ?? "integrated";
    confirmed = false;
    drafts = (grant?.tranches ?? []).map((item) => ({
      id: item.id, date: item.date, shares: item.shares, value: item.taxableValue ?? "", estimated: item.estimated,
    }));
    notice = "";
    error = "";
    if (!drafts.length) addTranche();
    editing = true;
  }

  function decimal(text: string): string | null {
    const value = text.trim();
    return /^\d+(\.\d{1,28})?$/.test(value) && /[1-9]/.test(value) ? value : null;
  }

  async function save() {
    if (saving || app.view?.settings.blurred) return;
    const total = decimal(totalShares);
    if (!name.trim() || Array.from(name.trim()).length > 30 || !total || !drafts.length) {
      error = "请填写授予名称、正数总股数和至少一个归属批次。";
      return;
    }
    if (method === "separate" && !confirmed) {
      error = "请确认符合股权激励单独计税条件。";
      return;
    }
    let id: string;
    try { id = original?.id ?? crypto.randomUUID(); }
    catch { error = "无法生成授予标识，请检查系统环境。"; return; }
    const tranches: EquityGrant["tranches"] = [];
    for (const draft of drafts) {
      const shares = decimal(draft.shares);
      const value = draft.value.replaceAll(",", "").trim();
      if (!/^\d{4}-\d{2}-\d{2}$/.test(draft.date) || !shares || (value && !/^\d+(\.\d{1,2})?$/.test(value))) {
        error = "请填写每批有效日期和正数股数；计税价值须为非负金额，最多两位小数。";
        return;
      }
      tranches.push({ id: draft.id, date: draft.date, shares, taxableValue: value || undefined, estimated: draft.estimated });
    }
    const grant: EquityGrant = { id, name: name.trim(), source, totalShares: total, taxMethod: method, tranches };
    const grants = (expected ?? []).filter((item) => item.id !== original?.id);
    grants.push(grant);
    saving = true;
    error = "";
    const saved = await app.equityChanges($state.snapshot(expected), grants, confirmed);
    saving = false;
    if (saved) { editing = false; notice = "已保存股权授予，工资和个税估算已更新。"; }
    else { error = app.error ?? "保存股权授予失败。"; app.error = null; }
  }

  async function remove({ grant, current }: { grant: EquityGrant; current: EquityGrant[] | null }) {
    if (saving || app.view?.settings.blurred) return;
    saving = true;
    const saved = await app.equityChanges(current, (current ?? []).filter((item) => item.id !== grant.id), false);
    saving = false;
    if (saved) { editing = false; error = ""; notice = "已删除授予，工资和个税估算已更新。"; }
    else { error = app.error ?? "删除股权授予失败。"; app.error = null; }
  }
  const handoff = focusHandoff();
</script>

<section class="card equity">
  <h2>股权授予与归属</h2>
  {#if app.view?.settings.blurred}
    <p class="secondary">金额已隐藏；恢复显示后可查看和编辑股权授予。未保存的输入会保留。</p>
  {:else}
    <p class="caption secondary">按实际批次填写归属日期、股数和整批人民币计税价值；价值留空时不计入个税。股票价值不计入到手现金，税款假设由工资代扣。</p>
    {#if !profile.equityGrants?.length}<p class="secondary">尚未添加股权授予。</p>{/if}
    {#each profile.equityGrants ?? [] as grant (grant.id)}
      <div class="record">
        <div class="record-heading">
          <strong>{grant.name}</strong>
          <span class="actions"><button disabled={saving} onclick={() => begin(grant)}>编辑</button><ConfirmAction disabled={saving} message={`删除“${grant.name}”及全部归属批次？工资和个税估算会重新计算。`} snapshot={() => ({ grant: structuredClone($state.snapshot(grant)), current: structuredClone($state.snapshot(profile.equityGrants ?? null)) })} onconfirm={remove} /></span>
        </div>
        <p class="caption secondary">{grant.source === "onboarding" ? "入职授予" : "在职授予"} · 授予 {grant.totalShares} 股 · {grant.taxMethod === "integrated" ? "并入工资计税" : "股权激励单独计税"}</p>
        {#each [...grant.tranches].sort((first, second) => first.date.localeCompare(second.date)) as tranche (tranche.id)}
          <p>{tranche.date} · {tranche.shares} 股 · {tranche.taxableValue === undefined ? "价值待填写" : `¥ ${formatMoney(tranche.taxableValue)} · ${tranche.estimated ? "估值" : "实际申报值"}`}</p>
        {/each}
        {#if grant.tranches.some((tranche) => tranche.date.startsWith(`${year}-`) && tranche.taxableValue === undefined)}
          <p class="caption warning">本年有批次未填写计税价值，未计入个税。</p>
        {/if}
      </div>
    {/each}
    {#if editing}
      <h3>{original ? "编辑股权授予" : "添加股权授予"}</h3>
      <label class="field">名称 <input type="text" maxlength="30" bind:value={name} placeholder="例如入职 RSU" {@attach handoff.enter} /></label>
      <label class="field">来源 <select bind:value={source}><option value="onboarding">入职授予</option><option value="employment">在职授予</option></select></label>
      <label class="field">授予总股数 <input type="text" inputmode="decimal" bind:value={totalShares} /></label>
      <label class="field">计税方式 <select bind:value={method}><option value="integrated">并入工资计税</option><option value="separate">股权激励单独计税</option></select></label>
      {#if method === "separate"}
        <label class="field">我已确认符合股权激励单独计税条件 <input type="checkbox" bind:checked={confirmed} /></label>
        <p class="caption warning">仅适用于符合规定条件的计划；有效期以政策数据为准，同一年与其他单独计税股权收入合并计算。</p>
      {/if}
      <h3>归属批次</h3>
      <p class="caption secondary">支持不规则及跨年批次；实际归属后应核对单位申报价值。</p>
      {#each drafts as draft (draft.id)}
        <div class="tranche">
          <label class="field">归属日期 <input type="date" bind:value={draft.date} /></label>
          <label class="field">股数 <input type="text" inputmode="decimal" bind:value={draft.shares} /></label>
          <label class="field">人民币计税价值（元，可留空） <input type="text" inputmode="decimal" bind:value={draft.value} /></label>
          <label class="field">按估值填写（非实际申报值） <input type="checkbox" bind:checked={draft.estimated} /></label>
          <button onclick={() => (drafts = drafts.filter((item) => item.id !== draft.id))}>移除批次</button>
        </div>
      {/each}
      <button onclick={addTranche} disabled={drafts.length >= 240}>添加归属批次</button>
      <div class="actions"><button disabled={saving} onclick={() => (editing = false)}>取消</button><button class="primary" disabled={saving} onclick={save}>保存授予</button></div>
    {:else}
      <button disabled={saving} onclick={() => begin(null)} data-focus-fallback {@attach handoff.leave}>添加股权授予</button>
    {/if}
    <p class="caption secondary">期权行权、卖出收益、从股票扣缴的税款及境外税费未计算；以单位和税务申报为准。</p>
    {#if notice}<p class="caption" role="status">{notice}</p>{/if}
    {#if error}<p class="caption warning" role="alert">{error}</p>{/if}
  {/if}
</section>

<style>
  .equity { display: flex; flex-direction: column; gap: 8px; }
  .equity > button { align-self: flex-start; }
  .record, .tranche { display: flex; flex-direction: column; gap: 6px; border: 1px solid var(--border); border-radius: 8px; padding: 10px; }
  .record p { margin: 0; }
  .record-heading, .actions { display: flex; align-items: center; justify-content: space-between; gap: 8px; }
  .actions { justify-content: flex-end; }
  input[type="text"], input[type="date"] { width: 180px; }
  .tranche > button { align-self: flex-start; }
</style>
