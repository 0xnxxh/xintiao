<script lang="ts">
  import { onMount } from "svelte";
  import { app } from "$lib/app.svelte";
  import { onShortcutStatus, shortcutStatus } from "$lib/api";
  import { shortcutFromKey, shortcutLabel } from "$lib/shortcut-input";
  import type { ShortcutAction, ShortcutBinding, ShortcutStatus } from "$lib/types";

  let status = $state<ShortcutStatus | null>(null);
  let recording = $state<ShortcutAction | null>(null);
  let busy = $state(false);
  let error = $state("");
  const actions: { id: ShortcutAction; label: string }[] = [
    { id: "blur", label: "隐藏 / 显示金额" },
    { id: "panel", label: "打开 / 关闭面板" },
  ];

  async function refresh() {
    try { status = await shortcutStatus(); }
    catch (failure) { error = String(failure); }
  }

  onMount(() => {
    const listener = onShortcutStatus(() => void refresh());
    void listener.then(refresh).catch((failure) => { error = String(failure); });
    return () => { void listener.then((unlisten) => unlisten()); };
  });

  async function save(action: ShortcutAction, updated: ShortcutBinding) {
    if (!app.view) return;
    busy = true;
    error = "";
    const expected = structuredClone($state.snapshot(app.view.settings.shortcuts[action]));
    if (!await app.updateShortcut(action, expected, updated)) error = app.error ?? "快捷键保存失败。";
    await refresh();
    busy = false;
  }

  function record(event: KeyboardEvent) {
    if (!recording) return;
    event.preventDefault();
    event.stopPropagation();
    if (event.key === "Escape" && !event.ctrlKey && !event.altKey && !event.metaKey) {
      recording = null;
      error = "";
      return;
    }
    if (/^(Control|Alt|Meta|Shift)/.test(event.code)) return;
    const accelerator = shortcutFromKey(event);
    if (!accelerator) {
      error = "请同时按住 Command、Control 或 Option；按 Esc 取消。";
      return;
    }
    const action = recording;
    recording = null;
    void save(action, { enabled: true, accelerator });
  }
</script>

<svelte:window onkeydown={record} />

<h3>全局快捷键</h3>
{#each actions as action (action.id)}
  {@const binding = app.view!.settings.shortcuts[action.id]}
  <div class="field">
    <span>{action.label}</span>
    <div>
      <button type="button" disabled={busy || !status?.initialized || !binding.enabled}
        aria-label={recording === action.id
          ? `正在录制${action.label}快捷键，按 Esc 取消`
          : `${action.label}快捷键 ${shortcutLabel(binding.accelerator)}，点击后按下新的组合键`}
        aria-pressed={recording === action.id}
        onclick={() => { recording = recording === action.id ? null : action.id; error = ""; }}>
        {recording === action.id ? "按下新的组合键…（Esc 取消）" : shortcutLabel(binding.accelerator)}
      </button>
      <label>
        <input type="checkbox" checked={binding.enabled} disabled={busy || !status?.initialized}
          onchange={(event) => save(action.id, { ...binding, enabled: event.currentTarget.checked })} />
        启用
      </label>
    </div>
  </div>
  {#if status?.[action.id].error}
    <p class="caption warning" role="alert">{action.label}：{status[action.id].active ? "更新失败，原快捷键仍生效" : "快捷键未生效"}：{status[action.id].error}</p>
  {/if}
{/each}
<p class="caption secondary">必须带 Command、Control 或 Option。注册失败时保留原设置。</p>
{#if error}<p class="caption warning" role="alert">{error}</p>{/if}
