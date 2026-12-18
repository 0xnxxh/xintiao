use serde::Serialize;
use std::collections::BTreeSet;

use jiff::tz::TimeZone;
use rust_decimal::Decimal;

use crate::allowance::AllowanceMode;
use crate::civil_date::CivilDate;
use crate::earnings_clock::{EarningsClock, EarningsSnapshot, WorkSchedule};
use crate::instant::Instant;
use crate::leave::LeaveResult;
use crate::money::Money;
use crate::overtime::OvertimeTodayImpact;
use crate::payday::{PaydayAdjustment, payday_date};
use crate::time_clock::ClockEntry;
use crate::user_profile::AmountBasis;
use crate::work_calendar::WorkCalendar;
use crate::year_projection::MonthResult;

/// 打卡联动时的输入：当前时刻、打卡记录和本地时区。
#[derive(Debug, Clone)]
pub struct ClockInput<'a> {
    pub now: Instant,
    pub entries: &'a [ClockEntry],
    pub time_zone: TimeZone,
}

type Months<'a> = &'a [Option<MonthResult>];

/// `Dashboard::make` 的输入。必填项由 `new` 给出，其余按需直接赋值。
#[derive(Debug, Clone)]
pub struct DashboardInput<'a> {
    pub date: CivilDate,
    pub second_of_day: i32,
    pub basis: AmountBasis,
    /// 不含请假、奖金和加班的当年工资推演
    pub months: Months<'a>,
    pub calendar: &'a WorkCalendar,
    pub schedule: &'a WorkSchedule,
    pub payday: i32,
    pub payday_adjustment: PaydayAdjustment,
    pub payday_calendar: Option<&'a WorkCalendar>,
    pub clock_input: Option<ClockInput<'a>>,
    pub leave: &'a [LeaveResult],
    /// 含请假但不含奖金和加班的当年工资推演
    pub leave_months: Option<Months<'a>>,
    /// 含奖金的推演，其他输入须与 `leave_months`（若提供）或 `months` 相同
    pub bonus_months: Option<Months<'a>>,
    /// 含加班的推演，其他输入须与含奖金的推演相同
    pub overtime_months: Option<Months<'a>>,
    pub overtime_today: Option<OvertimeTodayImpact>,
    pub trip_months: Option<Months<'a>>,
    pub trip_dates: Option<&'a BTreeSet<CivilDate>>,
}

impl<'a> DashboardInput<'a> {
    pub fn new(
        date: CivilDate,
        second_of_day: i32,
        basis: AmountBasis,
        months: Months<'a>,
        calendar: &'a WorkCalendar,
        schedule: &'a WorkSchedule,
        payday: i32,
    ) -> DashboardInput<'a> {
        DashboardInput {
            date,
            second_of_day,
            basis,
            months,
            calendar,
            schedule,
            payday,
            payday_adjustment: PaydayAdjustment::None,
            payday_calendar: None,
            clock_input: None,
            leave: &[],
            leave_months: None,
            bonus_months: None,
            overtime_months: None,
            overtime_today: None,
            trip_months: None,
            trip_dates: None,
        }
    }
}

/// 某一时刻看板上的全部数字。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Dashboard {
    pub snapshot: EarningsSnapshot,
    /// 本年累计已赚（所选口径，元）
    pub year_to_date: Decimal,
    pub year_to_date_available: bool,
    pub overtime_today: Option<OvertimeTodayImpact>,
    pub trip_today: Decimal,
    /// 公积金账户本年累计（个人 + 公司）
    pub housing_fund_year_to_date: Money,
    pub days_to_payday: i32,
    pub payday_available: bool,
}

fn month_result(list: Months<'_>, month: i32) -> Option<&MonthResult> {
    list[(month - 1) as usize].as_ref()
}

/// 两份推演里「有没有这个月」不一致，说明它们不是同一批输入算出来的。
fn mismatched(a: Months<'_>, b: Months<'_>) -> bool {
    a.iter().zip(b).any(|(x, y)| x.is_none() != y.is_none())
}

fn sum_decimal(values: impl Iterator<Item = Decimal>) -> Decimal {
    values.fold(Decimal::ZERO, |a, b| a + b)
}

impl Dashboard {
    pub fn make(input: &DashboardInput<'_>) -> Dashboard {
        let DashboardInput { date, basis, months, calendar, schedule, payday, payday_adjustment, .. } = *input;
        for other in [input.bonus_months, input.leave_months, input.overtime_months, input.trip_months] {
            assert!(other.is_none_or(|m| m.len() == months.len()), "各份推演的月份数须一致");
        }
        let basis_decimal =
            |list: Months<'_>, month: i32| month_result(list, month).map_or(Decimal::ZERO, |m| m.amount(basis).decimal());
        let amount = |y: i32, m: i32| -> Money {
            if y == date.year { month_result(months, m).map_or(Money::ZERO, |r| r.amount(basis)) } else { Money::ZERO }
        };
        let clock = EarningsClock::new(calendar.clone(), *schedule);
        let mut snap = match &input.clock_input {
            Some(clock_input) => {
                clock.punched_snapshot(clock_input.now, clock_input.entries, &clock_input.time_zone, |year, month| {
                    (year == date.year).then(|| amount(year, month))
                })
            }
            None => clock.snapshot(date, input.second_of_day, amount),
        };
        // 夜班跨年的凌晨属于上一年的班次，本年累计尚未开始
        let in_year = snap.work_date.year == date.year;
        let work_date = snap.work_date;
        let mut ytd = if in_year {
            sum_decimal((1..work_date.month).map(|m| basis_decimal(months, m))) + snap.month_to_date
        } else {
            Decimal::ZERO
        };
        let current_year_leave: Vec<&LeaveResult> =
            input.leave.iter().filter(|l| l.entry.date.year == date.year).collect();
        let has_leave_deduction = current_year_leave.iter().any(|l| l.deduction > Money::ZERO);
        let incomplete_leave_projection = input.leave_months.is_none_or(|projection| mismatched(months, projection));
        let missing_leave_projection =
            basis != AmountBasis::Gross && has_leave_deduction && incomplete_leave_projection;
        let overtime_baseline = input.bonus_months.or(input.leave_months).unwrap_or(months);
        let incomplete_overtime_projection =
            input.overtime_months.is_some_and(|projection| mismatched(overtime_baseline, projection));
        if missing_leave_projection || incomplete_overtime_projection {
            snap.amount_available = false;
        }
        if in_year && snap.amount_available && has_leave_deduction {
            let deductions = |filter: &dyn Fn(CivilDate) -> bool| {
                sum_decimal(current_year_leave.iter().filter(|l| filter(l.entry.date)).map(|l| l.deduction.decimal()))
            };
            let previous_months = deductions(&|d| d.month < work_date.month);
            let previous_days = deductions(&|d| d.month == work_date.month && d < work_date);
            let today_deduction = deductions(&|d| d == work_date);
            let mut applied_today = Decimal::ZERO;
            let paid_per_day = schedule.paid_seconds_per_day();
            if calendar.is_workday(work_date) && today_deduction > Decimal::ZERO {
                let count = calendar.workdays(work_date.year, work_date.month).len() as i64;
                let daily_amount = if count > 0 {
                    amount(work_date.year, work_date.month).decimal() / Decimal::from(count)
                } else {
                    Decimal::ZERO
                };
                if daily_amount > Decimal::ZERO && paid_per_day > 0 {
                    let capped_deduction = today_deduction.min(daily_amount);
                    if capped_deduction >= daily_amount {
                        applied_today = snap.today;
                        snap.today = Decimal::ZERO;
                        snap.per_second = Decimal::ZERO;
                    } else {
                        applied_today = snap.today * capped_deduction / daily_amount;
                        snap.today -= applied_today;
                        snap.per_second *= (daily_amount - capped_deduction) / daily_amount;
                    }
                    if snap.paid_seconds_today >= paid_per_day {
                        applied_today = today_deduction;
                    }
                } else if paid_per_day > 0 {
                    let fraction = if daily_amount < Decimal::ZERO {
                        snap.today / daily_amount
                    } else {
                        Decimal::from(snap.paid_seconds_today) / Decimal::from(paid_per_day)
                    };
                    applied_today = today_deduction * fraction.max(Decimal::ZERO).min(Decimal::ONE);
                    snap.today = Decimal::ZERO;
                    snap.per_second = Decimal::ZERO;
                }
            } else if !calendar.is_workday(work_date) {
                applied_today = today_deduction;
            }
            let adjustment = previous_days + applied_today;
            snap.month_to_date -= adjustment;
            ytd -= previous_months + adjustment;
        }
        let dim = CivilDate::days_in_month(date.year, date.month);
        let paid_through_month = date.month - if date.day < payday.min(dim) { 1 } else { 0 };
        let payday_calendar = input.payday_calendar.unwrap_or(calendar);
        let adjusted_dates: Option<Vec<CivilDate>> = if payday_adjustment == PaydayAdjustment::None {
            None
        } else {
            (1..=12).map(|m| payday_date(date.year, m, payday, payday_adjustment, payday_calendar).ok()).collect()
        };
        let invalid_paydays = payday_adjustment != PaydayAdjustment::None && adjusted_dates.is_none();
        if invalid_paydays {
            snap.amount_available = false;
        }
        // 已发薪的月份：这些月份里请假、奖金、加班带来的差额已经到手
        let paid_months: Vec<i32> = match &adjusted_dates {
            Some(dates) => (1..=12).filter(|m| dates[(*m - 1) as usize] <= date).collect(),
            None => (1..=paid_through_month).collect(),
        };
        let paid_in_snapshot_month: Vec<i32> = (1..=12)
            .filter(|&month| {
                if !in_year {
                    return false;
                }
                match &adjusted_dates {
                    Some(dates) => {
                        let payment = dates[(month - 1) as usize];
                        payment <= date && payment.year == work_date.year && payment.month == work_date.month
                    }
                    None => {
                        work_date.month == month
                            && (work_date.month < date.month || paid_through_month == date.month)
                    }
                }
            })
            .collect();
        let apply = |ytd: &mut Decimal, snap: &mut EarningsSnapshot, delta: &dyn Fn(i32) -> Decimal| {
            *ytd += sum_decimal(paid_months.iter().map(|m| delta(*m)));
            snap.month_to_date += sum_decimal(paid_in_snapshot_month.iter().map(|m| delta(*m)));
        };
        let tax_difference = |baseline: Months<'_>, other: Months<'_>, month: i32| -> Decimal {
            match (month_result(baseline, month), month_result(other, month)) {
                (Some(a), Some(b)) => a.total_tax().decimal() - b.total_tax().decimal(),
                _ => Decimal::ZERO,
            }
        };
        if basis != AmountBasis::Gross
            && let Some(leave_months) = input.leave_months
            && !missing_leave_projection
        {
            apply(&mut ytd, &mut snap, &|m| tax_difference(months, leave_months, m));
            let leave_this_month = current_year_leave
                .iter()
                .any(|l| l.entry.date.month == work_date.month && l.deduction > Money::ZERO);
            if in_year && leave_this_month {
                let current_month = input
                    .bonus_months
                    .and_then(|b| month_result(b, work_date.month))
                    .or_else(|| month_result(leave_months, work_date.month));
                if let Some(current_month) = current_month
                    && (current_month.amount(basis) < Money::ZERO
                        || amount(work_date.year, work_date.month) < Money::ZERO)
                {
                    snap.today = Decimal::ZERO;
                    snap.per_second = Decimal::ZERO;
                }
            }
        }
        if let Some(bonus_months) = input.bonus_months {
            apply(&mut ytd, &mut snap, &|m| {
                let baseline = input.leave_months.and_then(|l| month_result(l, m)).or_else(|| month_result(months, m));
                basis_decimal(bonus_months, m) - baseline.map_or(Decimal::ZERO, |r| r.amount(basis).decimal())
            });
        }
        if let Some(overtime_months) = input.overtime_months
            && !incomplete_overtime_projection
        {
            apply(&mut ytd, &mut snap, &|m| basis_decimal(overtime_months, m) - basis_decimal(overtime_baseline, m));
        }
        let trip_baseline =
            input.overtime_months.or(input.bonus_months).or(input.leave_months).unwrap_or(months);
        let incomplete_trip_projection =
            input.trip_months.is_some_and(|projection| mismatched(trip_baseline, projection));
        if incomplete_trip_projection {
            snap.amount_available = false;
        }
        let mut trip_today = Decimal::ZERO;
        if in_year
            && let Some(trip_months) = input.trip_months
            && !incomplete_trip_projection
        {
            let trip_amount = |day: CivilDate| -> Decimal {
                if day.year != date.year {
                    return Decimal::ZERO;
                }
                let Some(result) = month_result(trip_months, day.month) else { return Decimal::ZERO };
                sum_decimal(
                    result
                        .allowances
                        .iter()
                        .filter(|a| {
                            a.allowance.mode == AllowanceMode::PerTripDay
                                && a.eligible_trip_dates.as_ref().is_some_and(|dates| dates.contains(&day))
                                && (basis != AmountBasis::Gross || a.allowance.taxable)
                        })
                        .map(|a| a.allowance.amount.map_or(Decimal::ZERO, |m| m.decimal())),
                )
            };
            let elapsed_dates: Vec<CivilDate> = input
                .trip_dates
                .into_iter()
                .flatten()
                .copied()
                .filter(|d| d.year == date.year && *d <= work_date)
                .collect();
            ytd += sum_decimal(elapsed_dates.iter().map(|d| trip_amount(*d)));
            snap.month_to_date +=
                sum_decimal(elapsed_dates.iter().filter(|d| d.month == work_date.month).map(|d| trip_amount(*d)));
            if input.trip_dates.is_some_and(|dates| dates.contains(&work_date)) {
                trip_today = trip_amount(work_date);
                snap.today += trip_today;
            }
            if basis != AmountBasis::Gross {
                apply(&mut ytd, &mut snap, &|m| tax_difference(trip_baseline, trip_months, m));
            }
        }
        // 公积金按月入账：算到上个月为止
        let fund: Money =
            (1..date.month).map(|m| month_result(months, m).map_or(Money::ZERO, |r| r.housing_fund_deposit)).sum();

        let unadjusted_days = payday.min(dim) - date.day;
        let mut days: Option<i32> = Some(unadjusted_days);
        if unadjusted_days < 0 {
            let (next_year, next_month) = if date.month == 12 { (date.year + 1, 1) } else { (date.year, date.month + 1) };
            days = Some(dim - date.day + payday.min(CivilDate::days_in_month(next_year, next_month)));
        }
        if payday_adjustment != PaydayAdjustment::None {
            let month_index = date.year * 12 + date.month - 1;
            days = (12.max(month_index - 12)..=119_999.min(month_index + 24))
                .filter_map(|index| {
                    payday_date(index / 12, index % 12 + 1, payday, payday_adjustment, payday_calendar).ok()
                })
                .filter(|candidate| *candidate >= date)
                .min()
                .map(|next| next.day_number() - date.day_number());
        }
        let matching_clock = input.clock_input.as_ref().is_some_and(|clock_input| {
            clock_input
                .entries
                .iter()
                .filter(|e| {
                    e.work_date == work_date
                        && e.started_at <= clock_input.now
                        && e.ended_at.is_none_or(|end| end > e.started_at && end <= clock_input.now)
                })
                .count()
                == 1
        });
        let today_impact = input
            .overtime_today
            .filter(|impact| snap.is_clock_linked && snap.amount_available && matching_clock && impact.work_date == work_date);
        if let Some(impact) = today_impact {
            snap.today += impact.amount(basis).decimal();
        }
        Dashboard {
            year_to_date: ytd,
            year_to_date_available: !missing_leave_projection
                && !incomplete_overtime_projection
                && !incomplete_trip_projection
                && !invalid_paydays
                && (snap.amount_available || !in_year),
            overtime_today: today_impact,
            trip_today,
            housing_fund_year_to_date: fund,
            days_to_payday: days.unwrap_or(-1),
            payday_available: days.is_some(),
            snapshot: snap,
        }
    }
}
