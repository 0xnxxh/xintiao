// 后端（Rust）发给界面的数据。金额和小数一律是十进制字符串，界面不拿它们做精确运算。

export type AmountBasis = "gross" | "netCash" | "netWithHousingFund";
export type MenuBarStyle = "amount" | "iconAmount" | "icon" | "progress";
export type TotalsDisplay = "hidden" | "collapsed" | "expanded";
export type AmountFont = "system" | "tall" | "serif" | "monospace";
export type ShortcutAction = "blur" | "panel";
export interface ShortcutBinding { enabled: boolean; accelerator: string }
export interface ShortcutSettings { blur: ShortcutBinding; panel: ShortcutBinding }
export interface ShortcutStatus {
  initialized: boolean;
  blur: { active: boolean; error: string | null };
  panel: { active: boolean; error: string | null };
}
export type DayType = "workday" | "makeupWorkday" | "restDay" | "adjustedRest" | "statutoryHoliday";

export type WorkState =
  | { kind: "beforeWork"; secondsToStart: number }
  | { kind: "working"; secondsToEnd: number }
  | { kind: "lunchBreak"; secondsToResume: number }
  | { kind: "offWork" }
  | { kind: "restDay"; dayType: DayType; nextWorkday: string | null }
  | { kind: "waitingForClockIn" }
  | { kind: "clockedIn"; secondsToEnd: number }
  | { kind: "waitingForClockOut" }
  | { kind: "clockedOut" }
  | { kind: "clockAmountUnavailable" };

export interface EarningsSnapshot {
  state: WorkState;
  workDate: string;
  paidSecondsToday: number;
  perSecond: string;
  today: string;
  monthToDate: string;
  amountAvailable: boolean;
  isClockLinked: boolean;
}

export interface Dashboard {
  snapshot: EarningsSnapshot;
  yearToDate: string;
  yearToDateAvailable: boolean;
  tripToday: string;
  housingFundYearToDate: string;
  daysToPayday: number;
  paydayAvailable: boolean;
}

export interface TickView {
  atMs: number;
  today: string;
  dashboard: Dashboard | null;
  dashboards: Record<AmountBasis, Dashboard | null>;
  dayProgress: number;
  onLeave: boolean;
  earning: boolean;
  canUndoClock: boolean;
  missedClockOut: { entry: ClockEntry; suggestedEnd: number | null } | null;
}

export interface Settings {
  basis: AmountBasis;
  basisTabs: AmountBasis[];
  showBasisTabs: boolean;
  keepInDock: boolean;
  menuBarStyle: MenuBarStyle;
  totalsDisplay: TotalsDisplay;
  completenessDismissed: boolean;
  blurred: boolean;
  unlockPolicy: "off" | "everyTime" | "after1Minute" | "after5Minutes" | "after15Minutes";
  quoteAutoRefresh: boolean;
  quoteAutoRefreshDay: string | null;
  paydayReminderEnabled: boolean;
  autoBlurOnScreenUnlock: boolean;
  autoBlurOnExternalDisplay: boolean;
  hideFromCapture: boolean;
  unblurRequiresAuth: boolean;
  shortcuts: ShortcutSettings;
  appearance: Appearance;
}

export interface Appearance {
  theme: "auto" | "light" | "dark";
  amountMotion: "heartbeat" | "continuous" | "splitFlap";
  amountFont: AmountFont;
}

export type WeekPattern =
  | { doubleRest: Record<string, never> }
  | { singleRest: Record<string, never> }
  | { bigSmallWeek: { bigWeekContaining: string } }
  | { custom: { workWeekdays: number[] } };

export interface WorkSchedule {
  start: number;
  end: number;
  lunchStart?: number;
  lunchEnd?: number;
  lunchPaid: boolean;
  breakDisabled?: boolean;
}

/** 用户档案。这里只列出界面目前会读写的字段，其余字段原样带回后端。 */
export interface UserProfile {
  businessTripDates?: string[];
  cityID: string;
  customCityPolicy?: CustomCityPolicy;
  monthlySalary: string;
  salaryChanges?: SalaryChange[];
  allowances?: Allowance[];
  equityGrants?: EquityGrant[];
  esppPlans?: EsppPlan[];
  payrollAdjustments?: PayrollAdjustment[];
  bonusEntries?: BonusEntry[];
  startMonth: number;
  startYear?: number;
  lastAnnualReviewYear?: number;
  socialBase?: string;
  housingBase?: string;
  insuranceOverrides: Record<string, InsuranceOverride>;
  insuranceChoices: Record<string, string>;
  enabledOptionalItems: string[];
  specialDeductions: SpecialDeductionEntry[];
  schedule: WorkSchedule;
  weekPattern: WeekPattern;
  followsHolidays: boolean;
  dayOverrides: unknown[];
  payday: number;
  paydayAdjustment?: "none" | "previousWorkday" | "nextWorkday";
  clockRecordingEnabled?: boolean;
  clockUnlockEnabled?: boolean;
  clockEarningsEnabled?: boolean;
  clockAutoOvertimeEnabled?: boolean;
  clockEntries?: ClockEntry[];
  leaveEntries?: LeaveEntry[];
  customLeaveTypes?: CustomLeaveType[];
  leaveRules?: LeaveRules;
  overtimeRules?: OvertimeRules;
  overtimeEntries?: OvertimeEntry[];
  [key: string]: unknown;
}

export type CustomCityKind = "pension" | "medical" | "unemployment" | "injury" | "maternity" | "housingFund";
export interface CustomCityItem {
  kind: CustomCityKind;
  baseMin: string;
  baseMax: string;
  noBaseClamp: boolean;
  employerBase?: string | null;
  employerBaseMin?: string | null;
  employerBaseMax?: string | null;
  employeeRate: string;
  employerRate: string;
  employeeFixed: string;
  employerFixed: string;
  annualFixedMonth?: number | null;
  employeeAnnualFixed?: string | null;
  employerAnnualFixed?: string | null;
  rounding: "fen" | "jiao" | "yuan";
}
export interface CustomCityVersion {
  effectiveFrom: string;
  effectiveTo: string;
  exemptBaseCap: string;
  minimumWage: string;
  items: CustomCityItem[];
}
export interface CustomCityPolicy {
  name: string;
  province?: string | null;
  rentDeduction: string;
  versions: CustomCityVersion[];
}

export interface SalaryChange { year: number; month: number; salary: string }
export interface InsuranceOverride {
  base?: string;
  clampBase: boolean;
  employeeRate?: string;
  employerRate?: string;
}
export interface InsuranceSnapshot {
  cityId: string;
  monthlySalary: string;
  salaryChanges: SalaryChange[] | null;
  socialBase: string | null;
  housingBase: string | null;
  overrides: Record<string, InsuranceOverride>;
  choices: Record<string, string>;
  enabledOptional: string[];
}
export interface InsurancePolicyItem {
  id: string;
  name: string;
  optional: boolean;
  choiceGroup: string | null;
  effectiveFrom: string | null;
  baseMin: string | null;
  baseMax: string | null;
  noBaseClamp: boolean;
  employerBase: string | null;
  employerBaseMin: string | null;
  employerBaseMax: string | null;
  employeeRate: string | null;
  employerRate: string | null;
  employeeFixed: string | null;
  employerFixed: string | null;
  annualFixedMonth: number | null;
  employeeAnnualFixed: string | null;
  employerAnnualFixed: string | null;
  employeeRateRange: { min: string; max: string } | null;
  employerMatchesEmployee: boolean;
  source: { authority: string; title: string; url: string; checkedOn: string } | null;
}
export interface InsurancePolicyView {
  cityId: string;
  cityName: string;
  date: string;
  salary: string;
  items: InsurancePolicyItem[];
}
export interface BonusEntry { id: string; year: number; month: number; name: string; amount: string; method: "integrated" | "separate" }
export interface EquityGrant {
  id: string;
  name: string;
  source: "onboarding" | "employment";
  totalShares: string;
  taxMethod: "integrated" | "separate";
  tranches: { id: string; date: string; shares: string; taxableValue?: string; estimated: boolean }[];
}
export interface EsppPlan {
  id: string;
  name: string;
  market: "us" | "hk" | "shanghai" | "shenzhen" | "manual";
  code: string;
  currency: "CNY" | "USD" | "HKD";
  contributionRate: string;
  discountRate: string;
  lookback: boolean;
  startYear: number;
  startMonth: number;
  periodMonths: number;
  wholeShares: boolean;
  taxMethod: "integrated" | "separate";
  quote?: { price: string; priceDate: string; fxRate: string; fxDate: string; manual: boolean; name?: string };
  purchases?: { year: number; month: number; offeringPrice?: string; purchaseDatePrice?: string; fxRate?: string }[];
}
export interface EsppPurchase {
  periodStart: string;
  periodEnd: string;
  contributions: string;
  estimate: null | {
    offeringPrice: string | null;
    marketPrice: string;
    purchasePrice: string;
    fxRate: string;
    shares: string;
    cost: string;
    refund: string;
    gain: string;
    marketValue: string;
    usesLatestQuote: boolean;
    offeringPriceMissing: boolean;
  };
}
export interface EsppSummary {
  contributions: string;
  cost: string;
  refund: string;
  gain: string;
  marketValue: string;
  shares: string;
  taxImpact: string;
  missingPrice: boolean;
  usesLatestQuote: boolean;
}
export interface BonusComparison {
  integrated: { annualWithholding: string; annualNetCash: string };
  separate: { annualWithholding: string; annualNetCash: string };
  separateTax: string;
  nearestSafeAmount: string | null;
  leaveHolidayEstimateAffectsTax: boolean;
}
export interface BonusRecommendationOption {
  separateBonusId: string | null;
  scenario: { annualWithholding: string; annualNetCash: string };
}
export interface BonusRecommendation {
  current: { annualWithholding: string; annualNetCash: string };
  options: BonusRecommendationOption[];
  best: BonusRecommendationOption;
  leaveHolidayEstimateAffectsTax: boolean;
}
export interface Allowance {
  id: string;
  name: string;
  category: "oneTime" | "recurring" | "perDay" | "meal" | "transport" | "communication" | "travel" | "housing" | "other";
  mode: "monthly" | "perAttendedWorkday" | "perTripDay" | "byMonth";
  taxable: boolean;
  amount?: string;
  monthAmounts?: { year: number; month: number; amount: string }[];
  fromMonth: number;
  toMonth: number;
  excludeWeekends?: boolean;
  excludeHolidays?: boolean;
  period?: 1 | 3 | 6 | 12;
}
export interface PayrollAdjustment {
  id: string;
  name: string;
  kind: "taxableAddition" | "deductiblePayment" | "afterTaxAddition" | "afterTaxDeduction";
  amount: string;
  fromMonth: number;
  toMonth: number;
}
export interface WhatIfTotals {
  gross: string;
  employeeInsurance: string;
  tax: string;
  netCash: string;
  housingFundDeposit: string;
}
export interface WhatIfComparison {
  current: WhatIfTotals;
  hypothetical: WhatIfTotals;
  leaveHolidayEstimateAffectsTax: boolean;
}

export type DeductionShare = "full" | "half";
export type SpecialDeductionKind =
  | { childEducation: { children: number; share: DeductionShare } }
  | { infantCare: { children: number; share: DeductionShare } }
  | { elderlySupportOnlyChild: Record<string, never> }
  | { elderlySupportShared: { amount: string } }
  | { continuingEducationDegree: Record<string, never> }
  | { continuingEducationCertificate: Record<string, never> }
  | { housingLoanInterest: { share: DeductionShare } }
  | { housingRent: Record<string, never> };
export interface SpecialDeductionEntry { kind: SpecialDeductionKind; fromMonth: number; toMonth: number }

export type LeaveKind = "personal" | "unpaid" | "sick" | "paid" | "custom";
export type LeaveDuration = { fullDay: Record<string, never> } | { halfDay: Record<string, never> } | { minutes: { _0: number } };

export interface CustomLeaveType { id: string; name: string; paymentRate: string }
export interface LeaveRules {
  dayDivisor: "standard" | "scheduledWorkdays";
  personalPaymentRate: string;
  unpaidPaymentRate: string;
  sickPaymentRate: string;
  paidPaymentRate: string;
  sickTiers?: { startDay: number; paymentRate: string }[];
}
export interface OvertimeRules {
  unit: "minute" | "halfHour" | "hour";
  weekdayThresholdMinutes: number;
  dailyCapMinutes?: number;
  monthlyCapMinutes?: number;
  fixedBase?: string;
  weekdayMultiplier: string;
  restDayMultiplier: string;
  statutoryMultiplier: string;
}

export interface LeaveEntry {
  id: string;
  date: string;
  kind: LeaveKind;
  duration: LeaveDuration;
  paymentRate: string;
  customTypeID?: string;
  customTypeName?: string;
  minimumSickMonthlyPay?: string;
}

export interface SickPreviewRequest {
  start: string;
  end: string;
  duration: LeaveDuration;
  paymentRate: string;
  includeRestDays: boolean;
  sickLeaveStart?: string;
  expectedEntry?: LeaveEntry;
}

export interface SickPreview {
  days: {
    date: string;
    paymentRate: string;
    salary: string;
    estimatedMonthlyPay: string;
    floorAboveSalary: boolean;
    guidance: {
      minimumWage: { effectiveFrom: string; effectiveTo?: string; amount: string; source: string };
      source: { authority: string; title: string; url: string; publishedOn: string; checkedOn: string; docNumber?: string };
      monthlyFloor: string;
      belowFloor: boolean;
    } | null;
  }[];
  skippedDates: string[];
  missingHolidayYears: number[];
}

export interface OvertimeEntry {
  id: string;
  date: string;
  minutes: number;
  kind: "weekday" | "restDay" | "statutoryHoliday";
  isCompensated: boolean;
  paidNextMonth: boolean;
  baseOverride?: string;
  multiplier?: string;
  clockDerived?: boolean;
}

export interface ClockEntry {
  workDate: string;
  startedAt: number;
  endedAt?: number;
}

export interface ClockOvertimePreview {
  entry: ClockEntry;
  minutes: number;
  kind: OvertimeEntry["kind"];
  holidaysMissing: boolean;
}

export type ClockRecordAction =
  | { type: "save"; date: string; startTime: string; endDate?: string; endTime?: string; expected?: ClockEntry; confirmLong: boolean }
  | { type: "remove"; date: string; expected: ClockEntry };

export interface CalendarDay {
  date: string;
  dayType: DayType;
  overridden: boolean;
  trip: boolean;
  leave: boolean;
  overtime: boolean;
  clock: boolean;
}

export type CalendarAction =
  | { type: "workday"; works: boolean | null }
  | { type: "trip"; enabled: boolean }
  | { type: "leave"; kind: LeaveKind; customTypeId?: string; duration: LeaveDuration; paymentRate: string; includeRestDays: boolean; acceptMissingHolidays: boolean; sickLeaveStart?: string; expectedSickPreview?: SickPreview }
  | { type: "overtime"; minutes: number; paidNextMonth: boolean; acceptMissingHolidays: boolean; kind?: OvertimeEntry["kind"]; isCompensated?: boolean; baseOverride?: string; multiplier?: string }
  | { type: "editLeave"; expected: LeaveEntry; updated: LeaveEntry; expectedSickPreview?: SickPreview }
  | { type: "editOvertime"; expected: OvertimeEntry; updated: OvertimeEntry }
  | { type: "createLeaveType"; name: string; paymentRate: string }
  | { type: "editLeaveType"; expected: CustomLeaveType; updated: CustomLeaveType }
  | { type: "removeLeaveType"; expected: CustomLeaveType }
  | { type: "setLeaveRules"; expected: LeaveRules | null; updated: LeaveRules; acceptMissingHolidays: boolean }
  | { type: "setOvertimeRules"; expected: OvertimeRules | null; updated: OvertimeRules }
  | { type: "removeLeave"; expected: LeaveEntry }
  | { type: "removeOvertime"; expected: OvertimeEntry };

export interface ContributionLine {
  itemId: string;
  name: string;
  base: string;
  employerBase: string;
  employerDeclaredBase: string;
  employerBaseMin: string;
  employerBaseMax: string | null;
  declaredBase: string;
  baseMin: string;
  baseMax: string | null;
  noBaseClamp: boolean;
  employeeRate: string;
  employerRate: string;
  employeeFixed: string;
  employerFixed: string;
  employeeAnnualFixed: string;
  employerAnnualFixed: string;
  rounding: "fen" | "jiao" | "yuan";
  employee: string;
  employer: string;
  baseClamped: boolean;
  effectiveFrom: string;
}

export interface MonthResult {
  month: number;
  gross: string;
  baseSalary: string;
  adjustments: PayrollAdjustment[];
  allowances: { allowance: Allowance; days: number | null; amount: string; holidaysMissing: boolean }[];
  bonuses: { entry: BonusEntry; separateTax: string }[];
  leave: { entry: LeaveEntry; days: string; divisor: string; holidaysMissing: boolean; deduction: string }[];
  equityVests: { grant: EquityGrant; tranche: EquityGrant["tranches"][number] }[];
  housingFundTaxable: string;
  housingFundEmployerTaxable: string;
  leaveHolidayEstimateAffectsTax: boolean;
  separateBonusTax: string;
  equityTax: string;
  annuityEmployee: string;
  annuityEmployer: string;
  contributions: ContributionLine[];
  espp: { plan: EsppPlan; month: number; contribution: string; purchase: EsppPurchase | null }[];
  employeeInsurance: string;
  employerInsurance: string;
  specialAdditional: string;
  tax: {
    tax: string;
    rate: string;
    cumulativeTaxable: string;
    cumulativeIncome: string;
    cumulativeStandardDeduction: string;
    cumulativeExemptInsurance: string;
    cumulativeSpecialAdditional: string;
    cumulativeOtherDeductions: string;
    quickDeduction: string;
    cumulativeTaxDue: string;
    cumulativeWithheld: string;
  };
  netCash: string;
  housingFundDeposit: string;
  netWithHousingFund: string;
  employerCost: string;
  bracketJumped: boolean;
}

export interface PayslipDetail {
  text: string;
  sources: { label: string; source: { authority: string; title: string; url: string; checkedOn: string } }[];
  overtime: {
    entry: OvertimeEntry;
    paidMinutes: number;
    fee: string;
    base: string;
    multiplier: string;
    unitMinutes: number;
    weekdayThresholdMinutes: number;
    dailyCapMinutes: number | null;
    monthlyCapMinutes: number | null;
    monthlyRemainingMinutes: number | null;
  }[];
  flow: PayrollFlow;
  canShowComposition: boolean;
}
export interface PayslipReconciliation { estimated: string; actual: string; difference: string }

export interface CityChoice {
  id: string;
  name: string;
  province: string | null;
  referenceYear?: string | null;
}

export interface PayrollFlow {
  employerCost: string;
  gross: string;
  employerInsurance: string;
  employeeInsurance: string;
  tax: string;
  otherNetDeduction: string;
  netCash: string;
}

export interface AnnualBillView {
  bill: {
    employmentMonths: number;
    gross: string;
    tax: string;
    netCash: string;
    housingFundDeposit: string;
    pensionEmployee: string;
    taxRatePercent: string | null;
  };
  flow: PayrollFlow;
  canShowComposition: boolean;
  leaveHolidayEstimate: boolean;
  tripHolidayEstimate: boolean;
  equityMissingValue: boolean;
  hasEspp: boolean;
}

export interface AnnualNetTrend {
  month: number;
  netCash: string;
  bracketJumped: boolean;
  bonusIncrement: string | null;
  nonBonusCash: string | null;
}

export interface AppView {
  revision: number;
  privacyGeneration: number;
  needsOnboarding: boolean;
  problem: string | null;
  settings: Settings;
  cities: CityChoice[];
  profile: UserProfile | null;
  isMacos: boolean;
  unlockClockSupported: boolean;
  unlockClockMessage: { text: string; isError: boolean } | null;
  cityName: string | null;
  computedYear: number;
  holidaysMissing: boolean;
  paydayHolidaysMissing: boolean;
  months: (MonthResult | null)[];
  annualBill: AnnualBillView | null;
  annualTrend: (AnnualNetTrend | null)[] | null;
  annualTrendError: string | null;
  esppSummary: EsppSummary | null;
  esppSummaryError: string | null;
  quoteRefreshing: boolean;
  quoteError: string | null;
  reminderSupported: boolean;
  reminderStatus: { error: string | null; warning: string | null };
  reminderUpdating: boolean;
  privacyError: string | null;
  captureSupported: boolean;
  tick: TickView;
}
