<script lang="ts">
  import { app } from "$lib/app.svelte";
  import { refreshPaydayReminder } from "$lib/api";

  let busy = $state(false);
  let error = $state("");

  async function change(event: Event) {
    const input = event.currentTarget as HTMLInputElement;
    const enabled = input.checked;
    busy = true;
    error = "";
    if (!await app.setPaydayReminder(enabled)) error = app.error ?? "无法更新提醒。";
    input.checked = app.view?.settings.paydayReminderEnabled ?? false;
    busy = false;
  }

  async function retry() {
    error = "";
    try { await refreshPaydayReminder(); }
    catch (problem) { error = String(problem); }
  }
</script>

<section class="card reminder">
  <h2>通知</h2>
  {#if app.view?.reminderSupported}
    <label class="field">发薪日提醒 <input type="checkbox" checked={app.view.settings.paydayReminderEnabled} disabled={busy || app.view.reminderUpdating} onchange={change} /></label>
    <p class="caption secondary">默认关闭。按发薪日和休息日规则在当地时间上午 9 点提醒；日期不存在时取月末。通知不含金额，不代表实际到账。</p>
    {#if app.view.reminderUpdating}<p class="caption secondary" role="status">正在安排提醒…</p>{/if}
    {#if app.view.reminderStatus.error}<p class="caption warning" role="alert">{app.view.reminderStatus.error}</p>{/if}
    {#if app.view.reminderStatus.warning}<p class="caption warning">{app.view.reminderStatus.warning}</p>{/if}
    {#if app.view.settings.paydayReminderEnabled || app.view.reminderStatus.error}
      <button disabled={busy || app.view.reminderUpdating} onclick={retry}>{app.view.settings.paydayReminderEnabled ? "重新检查提醒" : "重试清除提醒"}</button>
    {/if}
    {#if error}<p class="caption warning" role="alert">{error}</p>{/if}
  {:else}
    <p class="caption secondary">当前平台暂不支持系统定时发薪提醒。</p>
  {/if}
</section>

<style>
  .reminder { display: flex; flex-direction: column; gap: 8px; }
  .reminder > button { align-self: flex-start; }
</style>
