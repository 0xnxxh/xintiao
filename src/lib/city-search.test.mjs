import { strict as assert } from "node:assert";
import { test } from "node:test";
import { customCityFromQuery, filterCities, searchCities } from "./city-search.ts";

const cities = [
  { id: "beijing", name: "北京", province: "北京" },
  { id: "shanghai", name: "上海", province: "上海" },
  { id: "suzhou", name: "苏州（市区）", province: "江苏" },
];

test("一个搜索词同时匹配省份和城市，并关联可用政策", () => {
  const results = searchCities("苏", cities);
  assert.ok(results.some((city) => city.province === "江苏" && city.name === "苏州" && city.id === "suzhou"));
  assert.ok(results.some((city) => city.province === "江苏" && city.name === "南京" && city.id === "custom"));
  assert.ok(searchCities("suzh", cities).some((city) => city.name === "苏州" && city.id === "suzhou"));
});

test("跨省份查找同一关键字，显示自治州完整名称", () => {
  const results = searchCities("延", cities);
  assert.ok(results.some((city) => city.province === "陕西" && city.name === "延安"));
  assert.ok(results.some((city) => city.province === "吉林" && city.name === "延边朝鲜族自治州"));
  assert.ok(searchCities("吉林 吉林", cities).some((city) => city.province === "吉林" && city.name === "吉林市"));
});

test("参考数据城市和自治州可直接选择，不进入自定义流程", () => {
  const available = [
    ...cities,
    { id: "estimate-gz", name: "广州", province: "广东" },
    { id: "estimate-yanb", name: "延边朝鲜族自治州", province: "吉林" },
    { id: "estimate-hainan-qionghai", name: "琼海", province: "海南" },
    { id: "estimate-hubei-qianjiang", name: "潜江", province: "湖北" },
  ];
  assert.equal(searchCities("广州", available).find((city) => city.name === "广州").id, "estimate-gz");
  assert.equal(searchCities("延边", available).find((city) => city.province === "吉林").id, "estimate-yanb");
  assert.equal(searchCities("海南 琼海", available).find((city) => city.name === "琼海").id, "estimate-hainan-qionghai");
  assert.equal(searchCities("潜江", available).find((city) => city.name === "潜江").id, "estimate-hubei-qianjiang");
});

test("筛选已关联的城市保留排序、政策优先级和目录外地区", () => {
  const policies = [
    { id: "suzhou-first", name: "苏州（市区）", province: "江苏" },
    { id: "suzhou-later", name: "苏州", province: "江苏" },
    { id: "extra", name: "苏州工业园区", province: "江苏" },
    { id: "extra", name: "重复地区", province: "江苏" },
  ];
  const all = searchCities("", policies);
  const results = filterCities("苏州", all);
  assert.deepEqual(results.filter((city) => city.name === "苏州"), [
    { id: "suzhou-first", province: "江苏", name: "苏州" },
    { id: "suzhou-later", province: "江苏", name: "苏州" },
  ]);
  assert.equal(results.find((city) => city.name === "苏州工业园区").id, "extra");
  assert.equal(all.filter((city) => city.id === "extra").length, 1);
  assert.deepEqual(filterCities("suzhou-first", all), [{ id: "suzhou-first", province: "江苏", name: "苏州" }]);
  assert.deepEqual(filterCities("苏州", all), searchCities("苏州", policies));
  assert.deepEqual(filterCities("", all), all);
});

test("目录外地区可从同一输入框创建，并识别省份", () => {
  assert.deepEqual(customCityFromQuery("江苏，某县"), { id: "province:江苏:某县", province: "江苏", name: "某县" });
  assert.deepEqual(customCityFromQuery("某地区"), { id: "custom", province: "", name: "某地区" });
  assert.equal(customCityFromQuery("  "), null);
});
