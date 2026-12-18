<script lang="ts" generics="T">
  import { tick } from "svelte";

  let { message, disabled = false, snapshot, onconfirm }: {
    message: string;
    disabled?: boolean;
    snapshot: () => T;
    onconfirm: (value: T) => void | Promise<void>;
  } = $props();
  let pending = $state.raw<{ value: T; message: string } | null>(null);
  // 两组按钮互相替换时，被移除的按钮会带走焦点；这里把焦点交给替换它的按钮。
  let returning = false;

  function close() {
    returning = true;
    pending = null;
  }

  async function confirm(event: MouseEvent) {
    const current = pending;
    const container = (event.currentTarget as HTMLElement).closest<HTMLElement>("section, dialog");
    close();
    if (!current) return;
    await onconfirm(current.value);
    await tick();
    // 删除成功后这一行连同按钮一起消失；把焦点留在所在区块，而不是丢回页面开头。
    if (document.activeElement !== document.body || !container?.isConnected) return;
    const target = container.querySelector<HTMLElement>("[data-focus-fallback]") ?? container;
    if (target === container && !container.hasAttribute("tabindex")) container.tabIndex = -1;
    target.focus();
  }

  function focusOnReturn(node: HTMLButtonElement) {
    if (!returning) return;
    returning = false;
    node.focus();
  }
</script>

{#if pending}
  <span class="confirmation">
    <span class="caption warning">{pending.message}</span>
    <button type="button" disabled={disabled} onclick={close} {@attach (node) => node.focus()}>取消</button>
    <button type="button" disabled={disabled} onclick={confirm}>确认删除</button>
  </span>
{:else}
  <button type="button" {disabled} onclick={() => (pending = { value: snapshot(), message })} {@attach focusOnReturn}>删除</button>
{/if}

<style>
  .confirmation { display: inline-flex; flex-wrap: wrap; align-items: center; justify-content: flex-end; gap: 8px; }
</style>
