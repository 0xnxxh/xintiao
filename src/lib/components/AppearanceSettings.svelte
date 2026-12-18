<script lang="ts">
  import { app } from "$lib/app.svelte";
  import { untrack } from "svelte";
  import type { Appearance } from "$lib/types";

  let { appearance }: { appearance: Appearance } = $props();
  let draft = $state<Appearance>(untrack(() => ({ ...appearance })));
  let error = $state("");
  let busy = $state(false);
  let version = 0;

  async function persist(next: Appearance) {
    draft = next;
    error = "";
    version += 1;
    if (busy) return;
    busy = true;
    while (true) {
      const currentVersion = version;
      const success = await app.updateSettings({ appearance: $state.snapshot(draft) });
      if (!success) {
        error = app.error ?? "无法保存外观设置。";
        if (currentVersion === version) {
          draft = { ...appearance };
          break;
        }
      } else if (currentVersion === version) break;
    }
    busy = false;
  }
</script>

<section class="card appearance">
  <h2>外观与动效</h2>
  <div class="setting-row">
    <span>主题</span>
    <div class="options" role="group" aria-label="主题">
      {#each [{ id: "auto", label: "跟随系统" }, { id: "light", label: "亮色" }, { id: "dark", label: "暗色" }] as option}
        <button type="button" class:selected={draft.theme === option.id} aria-pressed={draft.theme === option.id}
          onclick={() => persist({ ...draft, theme: option.id as Appearance["theme"] })}>{option.label}</button>
      {/each}
    </div>
  </div>
  <div class="setting-row">
    <span>金额动效</span>
    <div class="options" role="group" aria-label="金额动效">
      {#each [{ id: "heartbeat", label: "心跳" }, { id: "continuous", label: "连续" }, { id: "splitFlap", label: "翻牌" }] as option}
        <button type="button" class:selected={draft.amountMotion === option.id} aria-pressed={draft.amountMotion === option.id}
          onclick={() => persist({ ...draft, amountMotion: option.id as Appearance["amountMotion"] })}>{option.label}</button>
      {/each}
    </div>
  </div>
  <div class="setting-row">
    <span>主数字字体</span>
    <div class="options" role="group" aria-label="主数字字体">
      {#each [{ id: "system", label: "系统" }, { id: "tall", label: "修长" }, { id: "serif", label: "衬线" }, { id: "monospace", label: "等宽" }] as option}
        <button type="button" class:selected={draft.amountFont === option.id} aria-pressed={draft.amountFont === option.id}
          onclick={() => persist({ ...draft, amountFont: option.id as Appearance["amountFont"] })}>{option.label}</button>
      {/each}
    </div>
  </div>
  {#if error}<p class="caption warning" role="alert">{error}</p>
  {:else if busy}<p class="caption secondary" role="status">正在保存外观…</p>{/if}
</section>

<style>
  .appearance { display: flex; flex-direction: column; gap: 12px; }
  h2 { font-size: 14px; }
  .setting-row { display: flex; align-items: center; justify-content: space-between; gap: 12px; }
  .options { display: flex; flex-wrap: wrap; gap: 6px; justify-content: flex-end; }
  .options button.selected { border-color: var(--brand); background: var(--accent-bg); font-weight: 650; }
  @media (max-width: 600px) {
    .setting-row { align-items: flex-start; flex-direction: column; gap: 6px; }
    .options { justify-content: flex-start; }
  }
</style>
