<script lang="ts">
  import { exportBackup } from "$lib/api";
  import { app } from "$lib/app.svelte";
  import BackupRestore from "$lib/components/BackupRestore.svelte";

  let editing = $state(false);
  let password = $state("");
  let confirmation = $state("");
  let busy = $state(false);
  let error = $state("");
  let notice = $state("");

  $effect(() => {
    if (app.view?.settings.blurred) {
      password = "";
      confirmation = "";
      editing = false;
    }
  });

  function cancel() {
    password = "";
    confirmation = "";
    error = "";
    editing = false;
  }

  async function save() {
    if (busy || app.view?.settings.blurred) return;
    if (password !== confirmation) { error = "两次输入的密码不一致。"; return; }
    if (Array.from(password).length < 8 || new TextEncoder().encode(password).length > 1024) {
      error = "密码至少 8 个字符，最多 1024 字节。";
      return;
    }
    busy = true;
    error = "";
    notice = "";
    try {
      const file = await exportBackup(password);
      notice = file ? `已保存加密备份：${file}` : "已取消导出。";
      editing = false;
    } catch (problem) {
      error = String(problem);
    } finally {
      password = "";
      confirmation = "";
      busy = false;
    }
  }
</script>

<section class="card backup">
  <h2>加密备份</h2>
  <p class="caption secondary">备份包含薪资档案、金额口径和部分显示偏好，不包含主题、背景、本机隐私、通知和其他系统设置。请妥善保管密码，丢失后无法恢复。</p>
  {#if app.view?.settings.blurred}<p class="caption secondary">恢复显示金额后可导出。</p>
  {:else if editing}
    <label class="field">备份密码（至少 8 个字符） <input type="password" autocomplete="new-password" bind:value={password} disabled={busy} /></label>
    <label class="field">再次输入密码 <input type="password" autocomplete="new-password" bind:value={confirmation} disabled={busy} /></label>
    <div class="actions"><button disabled={busy} onclick={cancel}>取消</button><button class="primary" disabled={busy} onclick={save}>{busy ? "正在处理…" : "选择位置并导出"}</button></div>
  {:else}
    <button onclick={() => { editing = true; notice = ""; error = ""; }}>导出加密备份</button>
  {/if}
  {#if notice}<p class="caption" role="status">{notice}</p>{/if}
  {#if error}<p class="caption warning" role="alert">{error}</p>{/if}
  <BackupRestore />
</section>

<style>
  .backup { display: flex; flex-direction: column; gap: 8px; }
  .backup > button { align-self: flex-start; }
  .actions { display: flex; justify-content: flex-end; gap: 8px; }
</style>
