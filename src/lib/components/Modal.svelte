<script lang="ts">
  import { onMount } from "svelte";
  import type { Snippet } from "svelte";
  import { provideModal, type ModalHost } from "$lib/modal";

  let { label, onclose, children }: { label: string; onclose: () => void; children: Snippet } = $props();
  let dialog: HTMLDialogElement;
  const host = $state<ModalHost>({ close: () => onclose(), actions: null, status: null });
  provideModal(host);
  onMount(() => {
    const opener = document.activeElement;
    dialog.showModal();
    // 弹窗靠卸载关闭，浏览器不会自动归还焦点；这里交还给打开它的元素。
    return () => {
      dialog.close();
      if (opener instanceof HTMLElement && opener.isConnected) opener.focus();
    };
  });
</script>

<dialog bind:this={dialog} aria-label={label} oncancel={(event) => { event.preventDefault(); onclose(); }}>
  <div class="modal-header">
    <strong>{label}</strong>
    {#if host.actions}<div class="modal-actions">{@render host.actions()}</div>{/if}
    <button class="plain close" type="button" aria-label="关闭" title="关闭" onclick={onclose}>×</button>
    {#if host.status}<div class="modal-status">{@render host.status()}</div>{/if}
  </div>
  <div class="modal-body">{@render children()}</div>
</dialog>

<style>
  dialog { width: min(680px, calc(100vw - 32px)); max-height: min(85vh, 900px); padding: 0; border: 1px solid var(--border); border-radius: 16px; background: var(--page-bg); color: var(--text); box-shadow: 0 20px 70px #0005; }
  dialog::backdrop { background: #0008; }
  .modal-header { position: sticky; top: 0; z-index: 1; display: flex; flex-wrap: wrap; align-items: center; gap: 0 8px; padding: 14px 16px 4px; background: var(--page-bg); }
  .modal-header strong { flex: 1; }
  .modal-actions { display: flex; align-items: center; gap: 8px; }
  .modal-status { flex: 0 0 100%; text-align: right; }
  .close { font-size: 24px; line-height: 1; width: 30px; height: 30px; }
  .modal-body { display: flex; flex-direction: column; gap: 12px; padding: 14px; }
</style>
