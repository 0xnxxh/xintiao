<script lang="ts">
  import { customCityFromQuery, filterCities, searchCities, type CityResult } from "$lib/city-search";
  import type { CityChoice } from "$lib/types";

  let {
    value = $bindable(""), province = $bindable(""), cityName = $bindable(""), cities, onselect,
  }: {
    value: string; province?: string; cityName?: string; cities: CityChoice[];
    onselect?: (city: CityResult) => void;
  } = $props();
  const instance = $props.id();
  let input = $state("");
  let open = $state(false);
  let active = $state(0);
  let root: HTMLDivElement;
  const allCities = $derived(searchCities("", cities));
  const selected = $derived(value === "custom"
    ? { id: value, province, name: cityName }
    : allCities.find((city) => city.id === value)
      ?? (value.startsWith("province:") ? customCityFromQuery(value.slice(9).replace(":", "，")) : null));
  const label = $derived(selected ? formatCity(selected) : "");
  const selectedPolicy = $derived(cities.find((city) => city.id === value && city.id !== "custom"));
  const results = $derived(filterCities(input, allCities));
  const matches = $derived(results.slice(0, 60));
  const custom = $derived(customCityFromQuery(input));
  const showCustom = $derived(custom && !results.some(
    (city) => formatCity(city).replace(/[\s,，·]+/g, "") === input.replace(/[\s,，·]+/g, "")
      || city.name === input.trim(),
  ));
  const options = $derived(showCustom && custom ? [...matches, custom] : matches);

  $effect(() => {
    if (!open) input = label;
  });

  $effect(() => {
    if (open) document.getElementById(`${instance}-option-${active}`)?.scrollIntoView({ block: "nearest" });
  });

  function formatCity(city: { province: string; name: string }): string {
    return city.province && city.province !== city.name ? `${city.province}，${city.name}` : city.name;
  }

  function choose(city: CityResult) {
    onselect?.(city);
    value = city.id;
    province = city.province;
    cityName = city.name;
    input = formatCity(city);
    open = false;
  }

  function keydown(event: KeyboardEvent) {
    if (event.isComposing) return;
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      open = true;
      active = Math.max(0, Math.min(options.length - 1, active + (event.key === "ArrowDown" ? 1 : -1)));
    } else if (event.key === "Enter" && open && options[active]) {
      event.preventDefault();
      choose(options[active]);
    } else if (event.key === "Escape" && open) {
      event.preventDefault();
      open = false;
    }
  }
</script>

<div class="city-picker" bind:this={root} onfocusout={(event) => {
  if (!root.contains(event.relatedTarget as Node | null)) open = false;
}}>
  <label class="field" for="{instance}-input">工作城市</label>
  <input
    id="{instance}-input"
    role="combobox"
    aria-autocomplete="list"
    aria-expanded={open}
    aria-controls="{instance}-list"
    aria-activedescendant={open && options[active] ? `${instance}-option-${active}` : undefined}
    autocomplete="off"
    placeholder="搜索省份或城市"
    bind:value={input}
    onfocus={() => { open = true; active = 0; input = ""; }}
    oninput={() => { open = true; active = 0; }}
    onkeydown={keydown}
  />
  {#if open}
    <div class="results" role="listbox" id="{instance}-list" aria-label="城市搜索结果">
      {#each options as city, index (`${city.province}-${city.name}-${index}`)}
        <button
          type="button"
          role="option"
          tabindex="-1"
          id="{instance}-option-{index}"
          aria-selected={index === active}
          class:active={index === active}
          onpointerdown={(event) => event.preventDefault()}
          onclick={() => choose(city)}
        >
          <span>{formatCity(city)}</span>
          {#if city.id.startsWith("province:")}<span class="caption secondary">省内参考</span>
          {:else if city.id === "custom"}<span class="caption secondary">需填写数据</span>{/if}
        </button>
      {/each}
      {#if !options.length}<p class="caption secondary">输入城市名称搜索</p>{/if}
      {#if matches.length === 60}<p class="caption secondary">输入更多文字缩小范围</p>{/if}
      {#if showCustom && custom?.id === "custom"}<p class="caption secondary">输入“省份，地区”可使用省内参考值</p>{/if}
    </div>
  {/if}
  {#if !open && value && value !== "custom"}
    <p class="caption secondary">{value.startsWith("province:") ? "使用省内参考值估算" : `使用${selectedPolicy?.referenceYear ? ` ${selectedPolicy.referenceYear} 年` : ""}城市参考值估算`}，可在设置中调整。</p>
    {#if value.startsWith("province:新疆:")}
      <p class="caption secondary">兵团缴费标准可能不同，请核对后调整。</p>
    {/if}
  {/if}
</div>

<style>
  .city-picker { position: relative; display: flex; flex-direction: column; gap: 6px; }
  .results { position: absolute; z-index: 20; top: 100%; left: 0; right: 0; max-height: 260px; overflow-y: auto; padding: 4px; background: var(--card-bg); border: 1px solid var(--border); border-radius: 10px; box-shadow: 0 8px 24px #0003; }
  .results button { display: flex; justify-content: space-between; gap: 12px; width: 100%; text-align: left; border: 0; background: transparent; padding: 9px 10px; }
  .results button:hover, .results button.active { background: var(--accent-bg); }
  .results p { padding: 6px 10px; }
</style>
