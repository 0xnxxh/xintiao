import test from "node:test";
import assert from "node:assert/strict";
import { payslipBreakdown } from "./payslip-breakdown.ts";

test("工资明细解释奖金、补贴、请假及非现金股权而不重算金额", () => {
  const month = {
    baseSalary: "20000.00",
    adjustments: [],
    allowances: [{ allowance: { name: "餐补", mode: "perAttendedWorkday", taxable: true, amount: "30.00" }, days: 20, amount: "600.00", holidaysMissing: true }],
    bonuses: [{ entry: { name: "年终奖", method: "separate", amount: "12000.00" }, separateTax: "360.00" }],
    leave: [{ entry: { date: "2026-03-02", kind: "sick", paymentRate: "0.6", minimumSickMonthlyPay: "2400.00" }, days: "1", divisor: "21.75", deduction: "367.82", holidaysMissing: false }],
    equityVests: [{ grant: { name: "股票" }, tranche: { date: "2026-03-01", estimated: true, taxableValue: "10000.00" } }],
    espp: [],
  };
  const sections = payslipBreakdown(month);
  assert.equal(sections.find((section) => section.title === "补贴").items[0].amount, "600.00");
  assert.match(sections.find((section) => section.title === "补贴").items[0].note, /节假日未收录/);
  assert.match(sections.find((section) => section.title === "奖金").items[0].note, /单独计税/);
  assert.match(sections.find((section) => section.title === "请假扣款").items[0].formula, /参考下限/);
  assert.match(sections.find((section) => section.title === "股权归属").items[0].note, /非现金/);
});
