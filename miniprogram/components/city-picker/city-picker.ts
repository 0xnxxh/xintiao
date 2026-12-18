// 工作城市：一个输入框按省份或城市模糊搜索。搜索规则与桌面端相同（shared/city-search）。
import { cities, errorMessage } from "../../lib/session";
import { customCityFromQuery, searchCities, type CityResult } from "../../shared/city-search";
import type { CityChoice } from "../../shared/types";

const LIMIT = 30;

interface Row extends CityResult { note: string }

Component({
  properties: {
    /** 已选城市的显示名，没有选时为空 */
    selected: { type: String, value: "" },
  },
  data: {
    query: "",
    rows: [] as Row[],
    more: 0,
    problem: "",
  },
  lifetimes: {
    attached() {
      cities().then(
        (list) => { this.policies = list; },
        (error) => { this.setData({ problem: errorMessage(error) }); },
      );
    },
  },
  methods: {
    onInput(event: WechatMiniprogram.Input) {
      const query = event.detail.value;
      const policies: CityChoice[] = this.policies ?? [];
      // 小程序暂不支持手填缴费数据，只列出有参考数据的地区
      const found = query.trim()
        ? searchCities(query, policies).filter((city) => city.id !== "custom")
        : [];
      const typed = customCityFromQuery(query);
      if (typed && typed.id !== "custom" && !found.some((city) => city.id === typed.id)) found.push(typed);
      const rows = found.slice(0, LIMIT).map((city) => {
        const policy = policies.find((item) => item.id === city.id);
        const inherited = city.id.startsWith("province:");
        return {
          ...city,
          note: inherited ? `使用${city.province}省内参考` : policy?.referenceYear ? `${policy.referenceYear} 年参考` : "",
        };
      });
      this.setData({ query, rows, more: Math.max(found.length - LIMIT, 0) });
    },
    onChoose(event: WechatMiniprogram.TouchEvent) {
      const row = this.data.rows[event.currentTarget.dataset.index as number];
      this.setData({ query: "", rows: [], more: 0 });
      this.triggerEvent("change", { id: row.id, province: row.province, name: row.name });
    },
  },
} as WechatMiniprogram.Component.Options<
  { query: string; rows: Row[]; more: number; problem: string },
  { selected: { type: StringConstructor; value: string } },
  { onInput(event: WechatMiniprogram.Input): void; onChoose(event: WechatMiniprogram.TouchEvent): void },
  [],
  { policies?: CityChoice[] }
>);
