<script lang="ts">
  import { onMount } from "svelte";
  import { loginItemStatus, setLoginItem, type LoginItemStatus } from "$lib/api";

  let status = $state<LoginItemStatus | null>(null);
  let busy = $state(false);
  let error = $state("");

  async function refresh() {
    try { status = await loginItemStatus(); }
    catch (failure) { error = String(failure); }
  }

  onMount(() => { void refresh(); });

  async function change(event: Event) {
    const input = event.currentTarget as HTMLInputElement;
    busy = true;
    error = "";
    try { status = await setLoginItem(input.checked); }
    catch (failure) {
      error = String(failure);
      await refresh();
    }
    input.checked = status === "enabled" || status === "requiresApproval";
    busy = false;
  }
</script>

<label class="field">
  登录后自动启动
  <input type="checkbox" checked={status === "enabled" || status === "requiresApproval"}
    disabled={busy || status === null} onchange={change} />
</label>
{#if status === "requiresApproval"}
  <p class="caption warning" role="status">已请求登录启动，需在系统设置中允许后才会生效。</p>
  <button type="button" class="plain" onclick={refresh}>重新检查状态</button>
{:else if status === "notFound"}
  <p class="caption warning">系统当前找不到登录启动服务。可尝试启用；如失败请检查应用包和签名。</p>
{/if}
{#if error}<p class="caption warning" role="alert">{error}</p>{/if}
