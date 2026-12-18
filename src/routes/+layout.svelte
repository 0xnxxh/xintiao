<script lang="ts">
  import "../app.css";
  import { onMount } from "svelte";
  import { app } from "$lib/app.svelte";

  let { children } = $props();

  $effect(() => {
    const appearance = app.view?.settings.appearance;
    if (!appearance || typeof document === "undefined") return;
    const root = document.documentElement;
    root.dataset.colorMode = appearance.theme;
  });

  onMount(() => {
    const stopping = app.start();
    return () => void stopping.then((stop) => stop());
  });
</script>

{@render children()}
