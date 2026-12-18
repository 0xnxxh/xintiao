import { formatMoney, parseMoneyInput } from "./format.ts";

export function compareDecimal(first: string, second: string): number {
  const [firstWhole, firstFraction = ""] = first.split(".");
  const [secondWhole, secondFraction = ""] = second.split(".");
  const places = Math.max(firstFraction.length, secondFraction.length);
  const firstValue = BigInt(firstWhole + firstFraction.padEnd(places, "0"));
  const secondValue = BigInt(secondWhole + secondFraction.padEnd(places, "0"));
  return firstValue < secondValue ? -1 : firstValue > secondValue ? 1 : 0;
}

export function formatBaseRange(minimum: string, maximum: string | null, noBaseClamp: boolean): string {
  if (noBaseClamp) return "不设基数上下限";
  if (maximum === null) return `基数下限 ¥ ${formatMoney(minimum)}，不设上限`;
  return `基数范围 ¥ ${formatMoney(minimum)}–¥ ${formatMoney(maximum)}`;
}

export function baseRangeWarning(
  input: string, minimum: string | null, maximum: string | null, noBaseClamp: boolean, clampBase: boolean,
): string | null {
  if (noBaseClamp) return null;
  const base = parseMoneyInput(input);
  if (!base || minimum === null) return null;
  if (compareDecimal(base, minimum) < 0) {
    return clampBase ? `低于当地最低基数，将按 ¥ ${formatMoney(minimum)} 计算。` : "低于当地最低基数；已选择不截断，请核对。";
  }
  if (maximum !== null && compareDecimal(base, maximum) > 0) {
    return clampBase ? `高于当地最高基数，将按 ¥ ${formatMoney(maximum)} 计算。` : "高于当地最高基数；已选择不截断，请核对。";
  }
  return null;
}
