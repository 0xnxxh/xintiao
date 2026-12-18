<script lang="ts">
  import FormActions from "$lib/components/FormActions.svelte";
  import { useModal } from "$lib/modal";
  import { app } from "$lib/app.svelte";
  import type { UserProfile } from "$lib/types";

  let { profile, year }: { profile: UserProfile; year: number } = $props();
  let editing = $state(false);
  let expectedYear = $state<number | null>(null);
  let expectedMonth = $state(1);
  let month = $state(1);
  let saving = $state(false);
  let notice = $state("");
  const firstMonth = $derived(profile.startYear !== undefined && profile.startYear < year ? 1 : profile.startMonth);

  function begin() {
    app.error = null;
    notice = "";
    expectedYear = profile.startYear ?? null;
    expectedMonth = profile.startMonth;
    month = firstMonth;
    editing = true;
  }

  async function save() {
    if (saving || app.view?.settings.blurred) return;
    saving = true;
    const saved = await app.employmentStart(expectedYear, expectedMonth, year, month);
    saving = false;
    if (saved) {
      editing = false;
      notice = "已更新入职月份，工资估算已重新计算。";
      modal?.close();
    }
  }
  const modal = useModal();
</script>

<section class="card employment">
  <h2>入职信息</h2>
  {#if app.view?.settings.blurred}
    <p class="secondary">恢复显示金额后可编辑入职月份。未保存的选择会保留。</p>
  {:else}
    <p>当年从 {firstMonth} 月起计算本单位工资。</p>
    {#if profile.startYear === undefined}
      <p class="caption secondary">入职年份尚未确认，跨年仍按此月份计算。确认后，次年从 1 月起算。</p>
    {:else if profile.startYear < year}
      <p class="caption secondary">入职于 {profile.startYear} 年，本年从 1 月起算；修改月份表示本年重新入职。</p>
    {/if}
    {#if editing}
      <label class="field">当年入职月份
        <select bind:value={month}>
          {#each Array.from({ length: 12 }, (_, index) => index + 1) as value}
            <option {value}>{value} 月</option>
          {/each}
        </select>
      </label>
      <p class="caption secondary">保存后按 {year} 年 {month} 月入职计算；已有请假、加班或奖金与新日期冲突时不会保存。</p>
      <FormActions>
        {#snippet status()}{#if app.error}<p class="caption warning" role="alert">{app.error}</p>{/if}{/snippet}
        <button onclick={() => (editing = false)} disabled={saving}>取消</button>
        <button class="primary" onclick={save} disabled={saving}>保存入职月份</button>
      </FormActions>
    {:else}
      <button onclick={begin} disabled={saving}>修改入职月份</button>
    {/if}
    {#if notice}<p class="caption" role="status">{notice}</p>{/if}
    {#if app.error && !editing}<p class="caption warning" role="alert">{app.error}</p>{/if}
  {/if}
</section>

<style>
  .employment { display: flex; flex-direction: column; gap: 8px; }
  .employment > button { align-self: flex-start; }
</style>
