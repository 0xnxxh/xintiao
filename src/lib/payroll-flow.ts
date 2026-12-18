import type { PayrollFlow } from "./types";

type ComponentKey = "netCash" | "employeeInsurance" | "tax" | "employerInsurance" | "otherNetDeduction";
const components: { key: ComponentKey; name: string }[] = [
  { key: "netCash", name: "到手现金" },
  { key: "employeeInsurance", name: "个人缴纳" },
  { key: "tax", name: "预扣个税" },
  { key: "employerInsurance", name: "单位缴纳" },
  { key: "otherNetDeduction", name: "其他净扣" },
];

const fen = (value: string): bigint => BigInt(value.replace(".", ""));
function money(value: bigint): string {
  const absolute = value < 0n ? -value : value;
  return `${value < 0n ? "-" : ""}${absolute / 100n}.${(absolute % 100n).toString().padStart(2, "0")}`;
}

export function perHundred(amount: string, cost: string): string | null {
  const whole = fen(cost);
  if (whole <= 0n) return null;
  const part = fen(amount);
  const absolute = part < 0n ? -part : part;
  const rounded = (absolute * 10000n * 2n + whole) / (whole * 2n);
  return money(part < 0n ? -rounded : rounded);
}

export function composition(flow: PayrollFlow) {
  const cost = fen(flow.employerCost);
  if (cost <= 0n || components.some(({ key }) => fen(flow[key]) < 0n)) return null;
  return components.map(({ key, name }) => ({
    key, name, amount: flow[key], fraction: Number(fen(flow[key])) / Number(cost),
  }));
}

export function waterfall(flow: PayrollFlow) {
  const cost = fen(flow.employerCost);
  const gross = fen(flow.gross);
  const afterEmployee = gross - fen(flow.employeeInsurance);
  const afterTax = afterEmployee - fen(flow.tax);
  const net = fen(flow.netCash);
  const rows = [
    { key: "cost", name: "公司成本", start: 0n, end: cost, total: true },
    { key: "employerInsurance", name: "单位缴纳", start: cost, end: gross, total: false },
    { key: "gross", name: "税前收入", start: 0n, end: gross, total: true },
    { key: "employeeInsurance", name: "个人缴纳", start: gross, end: afterEmployee, total: false },
    { key: "tax", name: "个税", start: afterEmployee, end: afterTax, total: false },
    { key: "otherNetDeduction", name: "其他净扣", start: afterTax, end: net, total: false },
    { key: "netCash", name: "到手现金", start: 0n, end: net, total: true },
  ];
  return rows.map((row) => ({ ...row, change: money(row.total ? row.end : row.end - row.start) }));
}
