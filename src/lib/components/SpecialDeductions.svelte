<script lang="ts">
  import FormActions from "$lib/components/FormActions.svelte";
  import { focusHandoff } from "$lib/focus";
  import { app } from "$lib/app.svelte";
  import ConfirmAction from "$lib/components/ConfirmAction.svelte";
  import { formatMoney, parseMoneyInput } from "$lib/format";
  import { specialDeductionLabels as labels } from "$lib/labels";
  import type { DeductionShare, SpecialDeductionEntry, SpecialDeductionKind, UserProfile } from "$lib/types";

  let { profile }: { profile: UserProfile } = $props();
  type Choice = "childEducation" | "infantCare" | "elderlySupportOnlyChild" | "elderlySupportShared"
    | "continuingEducationDegree" | "continuingEducationCertificate" | "housingLoanInterest" | "housingRent";
  let editing = $state(false);
  let expected = $state<SpecialDeductionEntry[]>([]);
  let index = $state<number | null>(null);
  let choice = $state<Choice>("housingRent");
  let fromMonth = $state(1);
  let toMonth = $state(12);
  let children = $state(1);
  let share = $state<DeductionShare>("full");
  let amount = $state("");
  let saving = $state(false);
  let notice = $state("");
  let error = $state("");

  const amountValue = $derived(parseMoneyInput(amount));
  const valid = $derived(Number.isInteger(fromMonth) && fromMonth >= 1 && fromMonth <= 12
    && (choice === "continuingEducationCertificate" || (Number.isInteger(toMonth) && toMonth >= fromMonth && toMonth <= 12))
    && (!(choice === "childEducation" || choice === "infantCare") || (Number.isInteger(children) && children >= 1 && children <= 6))
    && (choice !== "elderlySupportShared" || amountValue !== null));

  function kindName(kind: SpecialDeductionKind): Choice {
    return Object.keys(kind)[0] as Choice;
  }

  function describe(entry: SpecialDeductionEntry): string {
    const kind = entry.kind;
    let detail = "";
    if ("childEducation" in kind || "infantCare" in kind) {
      const item = "childEducation" in kind ? kind.childEducation : kind.infantCare;
      detail = ` · ${item.children} 人 · 本人承担 ${item.share === "full" ? "100%" : "50%"}`;
    } else if ("housingLoanInterest" in kind) {
      detail = ` · 本人承担 ${kind.housingLoanInterest.share === "full" ? "100%" : "50%"}`;
    } else if ("elderlySupportShared" in kind) {
      detail = ` · 每月 ¥ ${formatMoney(kind.elderlySupportShared.amount)}`;
    }
    const months = "continuingEducationCertificate" in kind ? `${entry.fromMonth} 月一次` : `${entry.fromMonth}–${entry.toMonth} 月`;
    return `${labels[kindName(kind)]} · ${months}${detail}`;
  }

  function begin(position: number | null) {
    expected = structuredClone($state.snapshot(profile.specialDeductions));
    index = position;
    const entry = position === null ? null : expected[position];
    choice = entry ? kindName(entry.kind) : "housingRent";
    fromMonth = entry?.fromMonth ?? 1;
    toMonth = entry?.toMonth ?? 12;
    children = 1;
    share = "full";
    amount = "";
    if (entry) {
      const kind = entry.kind;
      if ("childEducation" in kind || "infantCare" in kind) {
        const item = "childEducation" in kind ? kind.childEducation : kind.infantCare;
        children = item.children;
        share = item.share;
      } else if ("housingLoanInterest" in kind) share = kind.housingLoanInterest.share;
      else if ("elderlySupportShared" in kind) amount = kind.elderlySupportShared.amount;
    }
    app.error = null;
    error = "";
    notice = "";
    editing = true;
  }

  function selectedKind(): SpecialDeductionKind {
    switch (choice) {
      case "childEducation": return { childEducation: { children, share } };
      case "infantCare": return { infantCare: { children, share } };
      case "elderlySupportOnlyChild": return { elderlySupportOnlyChild: {} };
      case "elderlySupportShared": return { elderlySupportShared: { amount: amountValue! } };
      case "continuingEducationDegree": return { continuingEducationDegree: {} };
      case "continuingEducationCertificate": return { continuingEducationCertificate: {} };
      case "housingLoanInterest": return { housingLoanInterest: { share } };
      case "housingRent": return { housingRent: {} };
    }
  }

  async function save() {
    if (!valid || saving || app.view?.settings.blurred) return;
    const entries = structuredClone($state.snapshot(expected));
    const entry = { kind: selectedKind(), fromMonth, toMonth: choice === "continuingEducationCertificate" ? fromMonth : toMonth };
    if (index === null) entries.push(entry);
    else entries[index] = entry;
    saving = true;
    error = "";
    const saved = await app.deductionsChanges($state.snapshot(expected), entries);
    saving = false;
    if (saved) {
      editing = false;
      notice = "已保存专项附加扣除，工资估算已更新。";
    } else {
      error = app.error ?? "保存专项附加扣除失败。";
      app.error = null;
    }
  }

  async function remove({ position, current }: { position: number; current: SpecialDeductionEntry[] }) {
    if (saving || app.view?.settings.blurred) return;
    saving = true;
    error = "";
    const saved = await app.deductionsChanges(current, current.filter((_, itemIndex) => itemIndex !== position));
    saving = false;
    if (saved) {
      editing = false;
      notice = "已删除专项附加扣除，工资估算已更新。";
    } else {
      error = app.error ?? "删除专项附加扣除失败。";
      app.error = null;
    }
  }
  const handoff = focusHandoff();
</script>

<section class="card deductions">
  <h2>专项附加扣除</h2>
  {#if app.view?.settings.blurred}
    <p class="secondary">恢复显示金额后可编辑专项附加扣除。未保存的输入会保留。</p>
  {:else}
    <p class="caption secondary">按已收录的全国和工作城市标准估算；多条项目会累计，请核对个人所得税 App、本人资格并避免重复填写。大病医疗在年度汇算时处理，不在此处计算。</p>
    {#if profile.specialDeductions.length === 0}<p class="secondary">暂无专项附加扣除。</p>{/if}
    {#each profile.specialDeductions as entry, position}
      <div class="record">
        <span>{describe(entry)}</span>
        <span class="actions"><button disabled={saving} onclick={() => begin(position)}>编辑</button><ConfirmAction disabled={saving} message="确定删除这项专项附加扣除？工资估算会重新计算。" snapshot={() => ({ position, current: structuredClone($state.snapshot(profile.specialDeductions)) })} onconfirm={remove} /></span>
      </div>
    {/each}
    {#if editing}
      <label class="field">扣除项目
        <select bind:value={choice} {@attach handoff.enter}>
          {#each Object.entries(labels) as [value, label]}
            <option {value}>{label}</option>
          {/each}
        </select>
      </label>
      {#if choice === "childEducation" || choice === "infantCare"}
        <label class="field">子女人数 <input type="number" min="1" max="6" bind:value={children} /></label>
      {/if}
      {#if choice === "childEducation" || choice === "infantCare" || choice === "housingLoanInterest"}
        <label class="field">本人承担比例
          <select bind:value={share}><option value="full">100%</option><option value="half">50%</option></select>
        </label>
      {/if}
      {#if choice === "elderlySupportShared"}
        <label class="field">本人每月分摊额（元） <input type="text" inputmode="decimal" bind:value={amount} /></label>
        <p class="caption secondary">分摊额不能超过政策规定上限。</p>
      {/if}
      <label class="field">{choice === "continuingEducationCertificate" ? "证书取得月份" : "开始月份"} <input type="number" min="1" max="12" bind:value={fromMonth} /></label>
      {#if choice !== "continuingEducationCertificate"}
        <label class="field">结束月份 <input type="number" min="1" max="12" bind:value={toMonth} /></label>
      {/if}
      <p class="caption secondary">房贷利息和住房租金不能在同一月份同时扣除；上述月份每年沿用，请在年度核对时更新。</p>
      {#if !valid}<p class="caption warning">请检查月份、人数和分摊额。</p>{/if}
      <FormActions>{#snippet status()}{#if error}<p class="caption warning" role="alert">{error}</p>{/if}{/snippet}<button onclick={() => (editing = false)} disabled={saving}>取消</button><button class="primary" onclick={save} disabled={!valid || saving}>保存扣除</button></FormActions>
    {:else}
      <button onclick={() => begin(null)} disabled={saving} data-focus-fallback {@attach handoff.leave}>添加扣除</button>
    {/if}
    {#if notice}<p class="caption" role="status">{notice}</p>{/if}
    {#if error && !editing}<p class="caption warning" role="alert">{error}</p>{/if}
  {/if}
</section>

<style>
  .deductions { display: flex; flex-direction: column; gap: 8px; }
  .deductions > button { align-self: flex-start; }
  .record, .actions { display: flex; justify-content: space-between; align-items: center; gap: 8px; }
  .actions { justify-content: flex-end; }
  input[type="number"], input[type="text"] { width: 110px; }
</style>
