<script lang="ts">
  import type { Snippet } from "svelte";
  import { useModal } from "$lib/modal";

  // 表单的保存、取消按钮和提示：在弹窗里显示在固定的标题栏，否则原地显示。
  let { status, children }: { status?: Snippet; children: Snippet } = $props();
  const modal = useModal();

  $effect(() => {
    if (!modal) return;
    modal.actions = children;
    modal.status = status ?? null;
    return () => {
      if (modal.actions !== children) return;
      modal.actions = null;
      modal.status = null;
    };
  });
</script>

{#if !modal}
  {#if status}{@render status()}{/if}
  <div class="actions">{@render children()}</div>
{/if}

<style>
  .actions { display: flex; flex-wrap: wrap; align-items: center; justify-content: flex-end; gap: 8px; }
</style>
