// 比较城市选择器每次输入时的旧路径与当前路径；不包含首次关联、渲染和用户交互耗时。
import { strict as assert } from "node:assert";
import { readFileSync } from "node:fs";
import { performance } from "node:perf_hooks";
import { customCityFromQuery, filterCities, searchCities } from "../src/lib/city-search.ts";

const data = JSON.parse(readFileSync(new URL("../data/cities.json", import.meta.url), "utf8"));
const policies = data.cities.map(({ id, name, province, year }) => ({ id, name, province, referenceYear: year }));
const allCities = searchCities("", policies);
const queries = ["北", "北京", "苏", "江苏 苏州", "广州", "延", "海", "shanghai"];

function showCustom(input, results) {
  const custom = customCityFromQuery(input);
  return Boolean(custom && !results.some((city) => {
    const label = city.province && city.province !== city.name ? `${city.province}，${city.name}` : city.name;
    return label.replace(/[\s,，·]+/g, "") === input.replace(/[\s,，·]+/g, "") || city.name === input.trim();
  }));
}
function previous(input) {
  return { matches: searchCities(input, policies).slice(0, 60), custom: showCustom(input, searchCities(input, policies)) };
}
function current(input) {
  const results = filterCities(input, allCities);
  return { matches: results.slice(0, 60), custom: showCustom(input, results) };
}
for (const query of queries) assert.deepEqual(current(query), previous(query));

function measure(fn) {
  let count = 0;
  const start = performance.now();
  for (let i = 0; i < 500; i++) {
    const result = fn(queries[i % queries.length]);
    count += result.matches.length + Number(result.custom);
  }
  return { ms: (performance.now() - start) / 500, count };
}
measure(previous);
measure(current);
const samples = Array.from({ length: 5 }, () => [measure(previous), measure(current)]);
const median = (values) => values.sort((a, b) => a - b)[Math.floor(values.length / 2)];
assert.ok(samples.every(([old, now]) => old.count === now.count));
const before = median(samples.map(([sample]) => sample.ms));
const after = median(samples.map(([, sample]) => sample.ms));
console.log(`城市政策 ${policies.length} 条；8 个查询，各组 500 次，5 组中位数（毫秒/次）`);
console.log(`旧路径 ${before.toFixed(3)}，当前路径 ${after.toFixed(3)}，比值 ${(before / after).toFixed(1)}x`);
console.log("不含首次关联、页面渲染、Tauri 后端和系统开销。");
