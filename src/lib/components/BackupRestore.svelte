<script lang="ts">
  import { onDestroy } from "svelte";
  import { cancelBackupRestore, previewBackup } from "$lib/api";
  import { app } from "$lib/app.svelte";

  let editing = $state(false);
  let password = $state("");
  let busy = $state(false);
  let pending = $state<{ token: string; city: string } | null>(null);
  let error = $state("");
  let notice = $state("");
  let alive = true;

  onDestroy(() => {
    alive = false;
    if (pending) void cancelBackupRestore(pending.token);
    password = "";
  });

  async function cancel() {
    const token = pending?.token;
    pending = null;
    password = "";
    editing = false;
    error = "";
    if (token) {
      try { await cancelBackupRestore(token); }
      catch (problem) { error = `取消恢复失败：${problem}`; }
    }
  }

  async function preview() {
    if (busy || !password) return;
    busy = true;
    error = "";
    notice = "";
    try {
      const result = await previewBackup(password);
      if (!alive) {
        if (result) await cancelBackupRestore(result.token);
        return;
      }
      pending = result;
      if (!pending) notice = "已取消选择备份。";
    } catch (problem) { error = String(problem); }
    finally { password = ""; busy = false; }
  }

  async function restore() {
    if (!pending || busy) return;
    const token = pending.token;
    busy = true;
    const saved = await app.restoreBackup(token);
    busy = false;
    pending = null;
    if (saved) {
      editing = false;
      notice = "备份已恢复，金额已隐藏。";
    } else error = app.error ?? "恢复失败。";
  }
</script>

<div class="restore">
  {#if editing}
    {#if pending}
      <p class="caption warning">备份城市：{pending.city}。恢复将替换当前薪资档案，不会合并记录；金额会隐藏，本机隐私、通知和其他系统设置保持不变。请先备份需要保留的当前数据。</p>
      <div class="actions"><button type="button" disabled={busy} onclick={cancel}>取消</button><button type="button" class="primary" disabled={busy} onclick={restore}>{busy ? "正在恢复…" : "确认替换并恢复"}</button></div>
    {:else}
      <label class="field">备份密码 <input type="password" autocomplete="off" bind:value={password} disabled={busy} /></label>
      <p class="caption secondary">仅支持薪跳导出的加密备份。</p>
      <div class="actions"><button type="button" disabled={busy} onclick={cancel}>取消</button><button type="button" disabled={busy || !password} onclick={preview}>{busy ? "正在处理…" : "选择文件并核对"}</button></div>
    {/if}
  {:else}
    <button type="button" onclick={() => { editing = true; notice = ""; error = ""; }}>从加密备份恢复</button>
  {/if}
  {#if error}<p class="caption warning" role="alert">{error}</p>{/if}
  {#if notice}<p class="caption" role="status">{notice}</p>{/if}
</div>

<style>
  .restore { display: flex; flex-direction: column; align-items: flex-start; gap: 8px; }
  .field { width: 100%; }
  .actions { display: flex; justify-content: flex-end; gap: 8px; width: 100%; }
</style>
