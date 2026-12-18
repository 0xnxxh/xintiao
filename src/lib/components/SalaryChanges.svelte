<script lang="ts">
  import FormActions from "$lib/components/FormActions.svelte";
  import { focusHandoff } from "$lib/focus";
  import { app } from "$lib/app.svelte";
  import ConfirmAction from "$lib/components/ConfirmAction.svelte";
  import { formatMoney, parseMoneyInput } from "$lib/format";
  import type { SalaryChange, UserProfile } from "$lib/types";

  let { profile, year }: { profile: UserProfile; year: number } = $props();
  let editing = $state(false);
  let original = $state<SalaryChange | null>(null);
  let expected = $state<SalaryChange[] | null>(null);
  let changeYear = $state(1);
  let changeMonth = $state(1);
  let amount = $state("");
  let saving = $state(false);
  let notice = $state("");
  const salary = $derived(parseMoneyInput(amount));
  const valid = $derived(Number.isInteger(changeYear) && changeYear >= 1 && changeYear <= 9999
    && Number.isInteger(changeMonth) && changeMonth >= 1 && changeMonth <= 12 && salary !== null);
  const changes = $derived([...(profile.salaryChanges ?? [])].sort((first, second) =>
    first.year - second.year || first.month - second.month));

  function begin(change: SalaryChange | null) {
    app.error = null;
    notice = "";
    expected = structuredClone($state.snapshot(profile.salaryChanges ?? null));
    original = change ? structuredClone($state.snapshot(change)) : null;
    changeYear = change?.year ?? year;
    changeMonth = change?.month ?? 1;
    amount = change?.salary ?? "";
    editing = true;
  }

  async function save() {
    if (!valid || !salary || saving || app.view?.settings.blurred) return;
    const next = (expected ?? []).filter((change) =>
      !original || change.year !== original.year || change.month !== original.month);
    next.push({ year: changeYear, month: changeMonth, salary });
    saving = true;
    const saved = await app.salaryChanges($state.snapshot(expected), next);
    saving = false;
    if (saved) {
      editing = false;
      notice = "已保存调薪记录，工资估算已更新。";
    }
  }

  async function remove({ change, current }: { change: SalaryChange; current: SalaryChange[] | null }) {
    if (saving || app.view?.settings.blurred) return;
    const next = (current ?? []).filter((item) => item.year !== change.year || item.month !== change.month);
    saving = true;
    const saved = await app.salaryChanges(current, next);
    saving = false;
    if (saved) {
      editing = false;
      notice = "已删除调薪记录，工资估算已更新。";
    }
  }
  const handoff = focusHandoff();
</script>

<section class="card salary-changes">
  <h2>调薪记录</h2>
  <p class="caption secondary">初始月薪之后，按生效月份使用最近一次调薪；留空的申报基数随月薪变化。</p>
  {#if app.view?.settings.blurred}
    <p class="secondary">金额已隐藏；恢复显示后可查看和编辑调薪记录。未保存的输入仍保留。</p>
  {:else}
    {#if changes.length === 0}<p class="secondary">暂无调薪记录。</p>{/if}
    {#each changes as change (`${change.year}-${change.month}`)}
      <div class="record">
        <span>{change.year} 年 {change.month} 月起 · ¥ {formatMoney(change.salary)}</span>
        <div class="actions">
          <button onclick={() => begin(change)} disabled={saving}>编辑</button>
          <ConfirmAction disabled={saving} message="确定删除这条调薪记录？工资估算会重新计算。" snapshot={() => ({ change: structuredClone($state.snapshot(change)), current: structuredClone($state.snapshot(profile.salaryChanges ?? null)) })} onconfirm={remove} />
        </div>
      </div>
    {/each}
    {#if !editing}
      <button onclick={() => begin(null)} disabled={saving} data-focus-fallback {@attach handoff.leave}>添加调薪</button>
    {:else}
      <label class="field">生效年份 <input type="number" min="1" max="9999" bind:value={changeYear} {@attach handoff.enter} /></label>
      <label class="field">生效月份 <input type="number" min="1" max="12" bind:value={changeMonth} /></label>
      <label class="field">调整后的税前月薪（元） <input type="text" inputmode="decimal" bind:value={amount} /></label>
      {#if !valid}<p class="caption warning">请填写有效年月及正数月薪，金额最多两位小数。</p>{/if}
      <FormActions>
        {#snippet status()}{#if app.error}<p class="caption warning" role="alert">{app.error}</p>{/if}{/snippet}
        <button onclick={() => (editing = false)} disabled={saving}>取消</button>
        <button class="primary" onclick={save} disabled={!valid || saving}>保存调薪</button>
      </FormActions>
    {/if}
    {#if notice}<p class="caption" role="status">{notice}</p>{/if}
    {#if app.error && !editing}<p class="caption warning" role="alert">{app.error}</p>{/if}
  {/if}
</section>

<style>
  .salary-changes { display: flex; flex-direction: column; gap: 8px; }
  .salary-changes > button { align-self: flex-start; }
  .record { display: flex; justify-content: space-between; align-items: center; gap: 8px; }
  .actions { display: flex; justify-content: flex-end; gap: 8px; }
  input[type="number"] { width: 100px; }
</style>
