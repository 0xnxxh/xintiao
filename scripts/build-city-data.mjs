import { readFile, writeFile } from "node:fs/promises";

const sourcePath = process.argv[2];
if (!sourcePath) throw new Error("Usage: node scripts/build-city-data.mjs <city-salary cities.json>");

const source = JSON.parse(await readFile(sourcePath, "utf8"));
const previous = JSON.parse(await readFile(new URL("../data/cities.json", import.meta.url), "utf8"));
const detailed = new Map(previous.cities.filter((city) => city.policy)
  .map((city) => [`${city.province}/${city.name.replace(/（.*$/, "")}`, city.policy]));
const directory = await readFile(new URL("../src/lib/city-directory.ts", import.meta.url), "utf8");
const regions = new Map([...directory.matchAll(/^  ([^:]+): "([^"]+)",$/gm)]
  .map((match) => [match[1], match[2].split(" ")]));
const municipalities = new Set(["北京", "天津", "上海", "重庆"]);
const decimal = (value) => {
  if (typeof value !== "number" || !Number.isFinite(value)) throw new Error(`Missing or invalid number: ${value}`);
  return String(value);
};
const insurance = (value, employeeNotPaid = false) => ({
  min: decimal(value.min), max: decimal(value.max),
  employee: decimal(value.emp ?? (employeeNotPaid ? 0 : undefined)), employer: decimal(value.comp),
});
const cities = source.map((city) => {
  const province = city.region === "直辖市" ? city.name : city.region;
  const regionCities = regions.get(province) ?? [];
  const candidates = regionCities.includes(city.name) ? [city.name]
    : regionCities.filter((name) => name.startsWith(city.name.replace(/州$/, "")));
  if (candidates.length !== 1) throw new Error(`Ambiguous city: ${province} ${city.name}: ${candidates.join(", ")}`);
  const cityName = candidates[0];
  if (municipalities.has(province) && cityName !== province) throw new Error(`Invalid municipality ${cityName}`);
  const estimate = {
    id: `estimate-${city.key}`, name: cityName, province, year: city.dataYear,
    pension: insurance(city.pension), medical: insurance(city.med),
    unemployment: insurance(city.unemp), maternity: insurance(city.mat, true), injury: insurance(city.inj, true),
    housing: { min: decimal(city.hf.min), max: decimal(city.hf.max), rate: decimal(city.hfRateMax / 100) },
    medicalFixed: decimal(city.medFixEmp), rent: decimal(city.rent),
  };
  if (province === "湖北") {
    for (const kind of ["pension", "medical", "unemployment", "maternity", "injury"]) {
      estimate[kind].min = "4552";
      estimate[kind].max = "22761";
    }
    estimate.year = "2025-2026";
  }
  if (province === "福建" && cityName === "厦门") estimate.maternity.employer = "0.007";
  if (province === "山东" && cityName === "威海") estimate.rent = "1100";
  if (province === "新疆") estimate.medical.max = null;
  const policy = detailed.get(`${province}/${cityName}`);
  if (policy) {
    estimate.id = policy.id;
    estimate.name = policy.name;
    estimate.policy = policy;
  }
  return estimate;
});
const hainan = cities.find((city) => city.province === "海南" && city.name === "海口");
if (!hainan) throw new Error("Missing Hainan reference");
for (const [id, name, maximum] of [
  ["qionghai", "琼海", "28463.67"], ["wenchang", "文昌", "27760.68"],
  ["wanning", "万宁", "26302.95"], ["dongfang", "东方", "26959.44"],
  ["wuzhishan", "五指山", "24551.07"], ["ledong", "乐东黎族自治县", "26157.39"],
  ["chengmai", "澄迈", "47416.41"], ["lingao", "临高", "26014.74"],
  ["dingan", "定安", "23431.38"], ["tunchang", "屯昌", "23701.77"],
  ["lingshui", "陵水黎族自治县", "27216.66"], ["changjiang", "昌江黎族自治县", "30837.15"],
  ["baoting", "保亭黎族苗族自治县", "26330.85"], ["qiongzhong", "琼中黎族苗族自治县", "27262.98"],
  ["baisha", "白沙黎族自治县", "24358.26"],
]) {
  if (!regions.get("海南").includes(name)) throw new Error(`Unknown Hainan city: ${name}`);
  const estimate = structuredClone(hainan);
  estimate.id = `estimate-hainan-${id}`;
  estimate.name = name;
  estimate.year = "2026";
  estimate.housing = { min: "2070", max: maximum, rate: hainan.housing.rate };
  estimate.rent = "800";
  cities.push(estimate);
}
const hubei = cities.find((city) => city.province === "湖北" && city.name === "荆州");
if (!hubei) throw new Error("Missing Hubei reference");
for (const [id, name, maximum, employerMedicalRate] of [
  ["xiantao", "仙桃", "19542", "0.077"],
  ["qianjiang", "潜江", "22204", "0.075"],
  ["tianmen", "天门", "18907", "0.075"],
]) {
  if (!regions.get("湖北").includes(name)) throw new Error(`Unknown Hubei city: ${name}`);
  const estimate = structuredClone(hubei);
  estimate.id = `estimate-hubei-${id}`;
  estimate.name = name;
  estimate.year = "2025-2026";
  estimate.medical.employer = employerMedicalRate;
  estimate.housing = { min: "1970", max: maximum, rate: "0.12" };
  estimate.rent = "800";
  cities.push(estimate);
}
if (new Set(cities.map((city) => city.id)).size !== cities.length) throw new Error("Duplicate city IDs");
if (new Set(cities.map((city) => `${city.province}/${city.name}`)).size !== cities.length) throw new Error("Duplicate city names");
const middle = (values) => {
  if (values.every((value) => value === null)) return null;
  if (values.some((value) => value === null)) throw new Error("Cannot combine capped and uncapped references");
  return [...values].sort((first, second) => Number(first) - Number(second))[Math.floor(values.length / 2)];
};
const provinces = [...regions.keys()].map((province) => {
  const members = cities.filter((city) => city.province === province);
  if (!members.length) throw new Error(`Missing province ${province}`);
  const result = {
    id: `parent-${province}`, name: province, province,
    year: [...new Set(members.flatMap((city) => city.year.split("-")))].sort().join("-"),
  };
  for (const kind of ["pension", "medical", "unemployment", "maternity", "injury", "housing"]) {
    result[kind] = Object.fromEntries(Object.keys(members[0][kind]).map((key) => [
      key, middle(members.map((city) => city[kind][key])),
    ]));
  }
  result.medicalFixed = middle(members.map((city) => city.medicalFixed));
  result.rent = "800";
  return result;
});
const inheritedCities = [...regions].flatMap(([province, names]) => names
  .filter((name) => !cities.some((city) => city.province === province
    && (city.name === name || city.name.startsWith(`${name}（`))))
  .map((name) => ({ province, name })));
const output = `{\n  "formatVersion": 1,\n  "cities": [\n${cities.map((city) => `    ${JSON.stringify(city)}`).join(",\n")}\n  ],\n  "provinces": [\n${provinces.map((province) => `    ${JSON.stringify(province)}`).join(",\n")}\n  ],\n  "inheritedCities": ${JSON.stringify(inheritedCities)}\n}\n`;
await writeFile(new URL("../data/cities.json", import.meta.url), output);
console.log(`Built ${cities.length} city and ${provinces.length} provincial references; ${inheritedCities.length} inherit from provinces`);
