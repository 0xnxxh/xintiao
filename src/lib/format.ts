// 显示用的格式化。金额字符串来自后端，这里只做取整和分组，不做业务计算。

export const HIDDEN = "••••";

/** 十进制字符串按「向下取整」保留 digits 位小数，整数部分每三位加逗号。 */
export function formatMoney(value: string | number, digits = 2): string {
  const text = typeof value === "number" ? value.toFixed(digits + 4) : value;
  const match = /^(-?)(\d+)(?:\.(\d+))?$/.exec(text.trim());
  if (!match) throw new Error(`金额格式不正确：${text}`);
  const [, sign, whole, fraction = ""] = match;
  let scaled = BigInt(whole + fraction.slice(0, digits).padEnd(digits, "0"));
  const dropped = /[1-9]/.test(fraction.slice(digits));
  // 负数向下取整是绝对值进一
  if (sign && dropped) scaled += 1n;
  const negative = sign === "-" && scaled !== 0n;
  const all = scaled.toString().padStart(digits + 1, "0");
  const head = all.slice(0, all.length - digits).replace(/\B(?=(\d{3})+(?!\d))/g, ",");
  const tail = digits > 0 ? "." + all.slice(all.length - digits) : "";
  return (negative ? "-" : "") + head + tail;
}

export function formatDuration(seconds: number): string {
  const minutes = Math.max(0, Math.ceil(seconds / 60));
  const hours = Math.floor(minutes / 60);
  const remainder = minutes % 60;
  return hours > 0 ? `${hours} 小时 ${remainder} 分` : `${minutes} 分钟`;
}

/** "0.1" → "10%" */
export function formatPercent(rate: string): string {
  return `${+(parseFloat(rate) * 100).toFixed(4)}%`;
}

export function parsePercentRate(value: string): string | null {
  if (!/^\d{1,3}(\.\d{1,26})?$/.test(value)) return null;
  const [whole, fraction = ""] = value.split(".");
  if (BigInt(whole) > 100n || (BigInt(whole) === 100n && /[1-9]/.test(fraction))) return null;
  const digits = BigInt(whole + fraction).toString().padStart(fraction.length + 3, "0");
  const split = digits.length - fraction.length - 2;
  return `${digits.slice(0, split)}.${digits.slice(split)}`;
}

export function rateToPercent(value: string): string {
  const [whole, fraction = ""] = value.split(".");
  const digits = whole + fraction.padEnd(2, "0");
  const split = whole.length + 2;
  const integer = digits.slice(0, split).replace(/^0+(?=\d)/, "");
  const remainder = digits.slice(split).replace(/0+$/, "");
  return remainder ? `${integer}.${remainder}` : integer;
}

/** 自 0 点起的秒数 ↔ "HH:mm" */
export function secondsToTime(seconds: number): string {
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${pad(Math.floor(seconds / 3600))}:${pad(Math.floor((seconds % 3600) / 60))}`;
}

export function timeToSeconds(time: string): number | null {
  const match = /^(\d{2}):(\d{2})$/.exec(time);
  if (!match) return null;
  const [h, m] = [Number(match[1]), Number(match[2])];
  return h < 24 && m < 60 ? h * 3600 + m * 60 : null;
}

/** 解析用户输入的金额：正数，最多两位小数，允许千分位逗号。返回规范化的字符串，不合规返回 null。 */
export function parseMoneyInput(text: string): string | null {
  const cleaned = text.replaceAll(",", "").trim();
  if (!/^\d+(\.\d{1,2})?$/.test(cleaned)) return null;
  return /[1-9]/.test(cleaned) ? cleaned : null;
}
