<script lang="ts">
  let { name }: { name: "detail" | "calendar" | "bonus" | "stock" | "settings" | "layout" | "eye" | "eye-off" | "pin" | "open-main" } = $props();
</script>

<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
  {#if name === "detail"}
    <path d="M6 3.5h8l4 4V20.5H6z" /><path d="M14 3.5v4h4M9 12h6M9 16h6" />
  {:else if name === "calendar"}
    <rect x="3.5" y="5.5" width="17" height="15" rx="2" /><path d="M7.5 3.5v4M16.5 3.5v4M3.5 10h17M8 14h.01M12 14h.01M16 14h.01M8 17h.01M12 17h.01" />
  {:else if name === "bonus"}
    <circle cx="12" cy="12" r="8.5" /><path d="m8.5 8 3.5 4 3.5-4M12 12v5M9 13h6M9 15h6" />
  {:else if name === "stock"}
    <path d="M4 4v16h16M7 15l4-4 3 2 5-6M16 7h3v3" />
  {:else if name === "settings"}
    <circle cx="12" cy="12" r="3" /><path d="M12 3.5v1.4M12 19.1v1.4M3.5 12h1.4M19.1 12h1.4M6 6l1 1M17 17l1 1M18 6l-1 1M7 17l-1 1" /><circle cx="12" cy="12" r="7" />
  {:else if name === "layout"}
    <rect x="3.5" y="4.5" width="17" height="15" rx="2" /><path d="M9 4.5v15" />
  {:else if name === "pin"}
    <path d="M9 3.5h6l-.8 5 2.8 3v2H7v-2l2.8-3zM12 13.5v7" />
  {:else if name === "open-main"}
    <rect x="3.5" y="5" width="17" height="14" rx="2" /><path d="M3.5 9h17M9.5 15.5l5-5M10.5 10.5h4v4" />
  {:else}
    <path d="M2.5 12s3.5-5.5 9.5-5.5 9.5 5.5 9.5 5.5-3.5 5.5-9.5 5.5S2.5 12 2.5 12z" /><circle cx="12" cy="12" r="2.5" />
    {#if name === "eye-off"}<path d="M4 4l16 16" />{/if}
  {/if}
</svg>

<style>
  svg { width: 18px; height: 18px; flex: none; }
</style>
