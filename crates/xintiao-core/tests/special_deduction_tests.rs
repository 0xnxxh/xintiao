mod common;

use common::*;
use xintiao_core::error::SpecialDeductionError;
use xintiao_core::special_deductions::{DeductionShare, SpecialDeductionEntry, SpecialDeductionKind};

#[test]
fn amounts() {
    let d = test_standards()
        .monthly_deductions(
            &[
                SpecialDeductionEntry::new(SpecialDeductionKind::ChildEducation {
                    children: 2,
                    share: DeductionShare::Half,
                }),
                SpecialDeductionEntry::months(
                    SpecialDeductionKind::InfantCare { children: 1, share: DeductionShare::Full },
                    6,
                    12,
                ),
                SpecialDeductionEntry::new(SpecialDeductionKind::ElderlySupportShared { amount: yuan(1_000) }),
                SpecialDeductionEntry::months(SpecialDeductionKind::ContinuingEducationCertificate, 9, 12),
                SpecialDeductionEntry::months(SpecialDeductionKind::HousingRent, 1, 5),
                SpecialDeductionEntry::months(
                    SpecialDeductionKind::HousingLoanInterest { share: DeductionShare::Half },
                    6,
                    12,
                ),
            ],
            yuan(1_500),
        )
        .unwrap();
    assert_eq!(
        d.iter().map(|x| x.amount).collect::<Vec<_>>(),
        [2_000, 2_000, 1_000, 3_600, 1_500, 500].map(yuan).to_vec()
    );
    assert!(d[1].from_month == 6 && d[1].to_month == 12);
    assert!(d[3].from_month == 9 && d[3].to_month == 9);
}

#[test]
fn loan_and_rent_are_mutually_exclusive() {
    let result = test_standards().monthly_deductions(
        &[
            SpecialDeductionEntry::months(SpecialDeductionKind::HousingRent, 1, 5),
            SpecialDeductionEntry::months(
                SpecialDeductionKind::HousingLoanInterest { share: DeductionShare::Full },
                5,
                12,
            ),
        ],
        yuan(1_500),
    );
    assert_eq!(result, Err(SpecialDeductionError::LoanAndRentOverlap { month: 5 }));
}

#[test]
fn shared_elderly_cap() {
    let result = test_standards().monthly_deductions(
        &[SpecialDeductionEntry::new(SpecialDeductionKind::ElderlySupportShared { amount: yuan(1_600) })],
        yuan(1_500),
    );
    assert_eq!(result, Err(SpecialDeductionError::SharedElderlyAmountExceedsCap { cap: yuan(1_500) }));
}
