import { strict as assert } from "node:assert";
import { test } from "node:test";
import { composition, perHundred, waterfall } from "./payroll-flow.ts";

const flow = {
  employerCost: "27480.00", gross: "20000.00", employerInsurance: "7480.00",
  employeeInsurance: "4403.00", tax: "317.91", otherNetDeduction: "0.00",
  netCash: "15279.09",
};

test("成本构成使用公司成本作为分母，精确四舍五入", () => {
  assert.equal(perHundred(flow.netCash, flow.employerCost), "55.60");
  assert.equal(perHundred("-1.00", "6.00"), "-16.67");
  assert.equal(perHundred("1.00", "0.00"), null);
  assert.ok(Math.abs(composition(flow).reduce((sum, item) => sum + item.fraction, 0) - 1) < 1e-12);
});

test("瀑布图保留净加项及负数的方向", () => {
  const steps = waterfall({ ...flow, otherNetDeduction: "-300.00", netCash: "15579.09" });
  assert.equal(steps.find((step) => step.key === "otherNetDeduction").change, "300.00");
  assert.equal(steps.at(-1).change, "15579.09");
  assert.equal(steps.find((step) => step.key === "employeeInsurance").change, "-4403.00");
});

test("不能表示为非负占比时不输出构成图", () => {
  assert.equal(composition({ ...flow, otherNetDeduction: "-1.00" }), null);
  assert.equal(composition({ ...flow, employerCost: "0.00" }), null);
});
