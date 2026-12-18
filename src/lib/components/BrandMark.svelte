<script lang="ts">
  import { base } from "$app/paths";
  let { size = 28 }: { size?: number } = $props();
</script>

<img src="{base}/logo.svg" width={size} height={size} alt="" aria-hidden="true" />
