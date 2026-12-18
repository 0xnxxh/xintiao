import type { CityChoice } from "./types";
import { cityDirectory } from "./city-directory.ts";

export interface CityResult {
  id: string;
  province: string;
  name: string;
}

function matches(text: string, query: string): boolean {
  let position = 0;
  for (const character of text.toLowerCase()) {
    if (character === query[position]) position += 1;
    if (position === query.length) return true;
  }
  return false;
}

export function searchCities(search: string, policies: CityChoice[]): CityResult[] {
  const results = cityDirectory.map(({ province, name }) => {
    const policy = policies.find((city) => city.id !== "custom"
      && city.province === province
      && (city.name === name || city.name.startsWith(`${name}（`)));
    return { province, name, id: policy?.id ?? "custom" };
  });
  for (const policy of policies) {
    if (policy.id !== "custom" && !results.some((city) => city.id === policy.id)) {
      results.push({ id: policy.id, name: policy.name, province: policy.province ?? "" });
    }
  }
  return filterCities(search, results);
}

/** 按输入筛选已关联政策的城市；输入变化时无需重新关联。 */
export function filterCities(search: string, cities: CityResult[]): CityResult[] {
  const query = search.trim().toLowerCase().replace(/[\s,，·]+/g, "");
  return cities.filter((city) => !query || matches(`${city.province}${city.name}`.toLowerCase(), query)
    || (city.id !== "custom" && matches(city.id.toLowerCase(), query)))
    .sort((left, right) => Number(right.name.includes(query)) - Number(left.name.includes(query)));
}

export function customCityFromQuery(search: string): CityResult | null {
  const text = search.trim();
  if (!text) return null;
  const parts = text.split(/[,，·]/).map((part) => part.trim());
  if (parts.length === 2 && parts[0] && parts[1]) {
    const province = cityDirectory.find((city) => city.province === parts[0].replace(/省$/, ""))?.province;
    if (province && !parts[1].includes(":") && parts[1].length <= 30) {
      return { id: `province:${province}:${parts[1]}`, province, name: parts[1] };
    }
  }
  return { id: "custom", province: "", name: text };
}
