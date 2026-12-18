import type { AnnualNetTrend } from "./types";

type Bar = { top: number; height: number; bonusHeight: number };

export function trendGeometry(months: (AnnualNetTrend | null)[], blurred: boolean): { zero: number; bars: (Bar | null)[] } {
  if (blurred) {
    return { zero: 100, bars: months.map((month) => month ? { top: 68, height: 32, bonusHeight: 0 } : null) };
  }
  const amounts = months.map((month) => month ? Number(month.netCash) : 0);
  const maximum = Math.max(0, ...amounts);
  const minimum = Math.min(0, ...amounts);
  const span = Math.max(maximum - minimum, 0.01);
  const zero = maximum / span * 100;
  return {
    zero,
    bars: months.map((month) => {
      if (!month) return null;
      const net = Number(month.netCash);
      const height = Math.abs(net) / span * 100;
      const stackable = month.bonusIncrement !== null && month.nonBonusCash !== null
        && Number(month.bonusIncrement) >= 0 && Number(month.nonBonusCash) >= 0;
      return {
        top: net >= 0 ? zero - height : zero,
        height,
        bonusHeight: stackable ? Number(month.bonusIncrement) / span * 100 : 0,
      };
    }),
  };
}
