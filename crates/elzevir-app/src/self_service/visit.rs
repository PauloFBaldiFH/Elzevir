// SPDX-License-Identifier: GPL-3.0-or-later
//! What a patron does at a station (docs/specs/circulation/self-service.md, items 8 to 12), by
//! the rules of a self-check terminal (docs/specs/circulation/sip2.md, items 26 to 28).

use elzevir_domain::catalog::{BranchId, ItemId, Money};
use elzevir_domain::checkin::Destination;
use elzevir_domain::checkout::{Confirm, Impossible};
use elzevir_domain::patron::PatronId;
use elzevir_domain::policy::CirculationPolicy;
use elzevir_domain::renewal::RenewalRefusal;
use jiff::Zoned;

use super::{AtStationError, Place, SelfService, StationAct};
use crate::circulation_rules::{
    CirculationCommand, CirculationDeskError, CirculationOutput, CirculationRefusal,
};
use crate::loans::{
    CheckedIn, CheckinRefusal, CheckinRequest, CheckoutRefusal, CheckoutRequest, LoanDesk,
    RenewRefusal, RenewRequest,
};
use crate::self_check::{SelfCheck, SelfCheckItem};

/// Where a patron serves themselves, and what it reads and writes with.
#[derive(Clone, Copy)]
pub struct Counter<'a> {
    /// The station, or the patron's own device.
    pub place: Place,
    /// The branch it is at.
    pub branch: BranchId,
    /// The stations, which write.
    pub stations: &'a dyn SelfService,
    /// The loans.
    pub loans: &'a dyn LoanDesk,
    /// The Items by barcode.
    pub items: &'a dyn SelfCheck,
}

/// A book that went with the patron, or stays with them for longer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Handed {
    /// Its barcode.
    pub barcode: String,
    /// Its title.
    pub title: String,
    /// When it is due.
    pub due: Zoned,
}

/// What the patron already said "yes" to, of a book read to be lent.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Accepted {
    /// What it costs.
    pub cost: Option<Money>,
    /// To borrow with a debt over the limit, where the library lets them (item 20).
    pub debt: bool,
}

/// The answer to a book read to be lent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LendAnswer {
    /// It was lent.
    Lent {
        /// The book.
        book: Handed,
        /// The loan is shorter, for others wait for the title.
        shorter: bool,
        /// The patron had the title before, where the library asks for that to be told.
        had_before: bool,
    },
    /// The patron already has it; nothing was done.
    Yours(Handed),
    /// Lending it costs this, which the patron did not accept yet.
    Costs {
        /// Its barcode.
        barcode: String,
        /// Its title.
        title: String,
        /// What it costs.
        amount: Money,
    },
    /// The patron owes more than the limit, and may borrow by saying "yes" to it (item 20).
    WithDebt {
        /// Its barcode.
        barcode: String,
        /// Its title.
        title: String,
        /// What it costs besides, when it does.
        amount: Option<Money>,
    },
    /// It was not lent.
    Refused {
        /// Its title, when the barcode is of an Item.
        title: Option<String>,
        /// Why.
        why: Why,
    },
}

/// Why a book was not lent at a station, as the patron is told. Nothing here says who else has
/// the book or waits for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// No Item has the barcode.
    Unknown,
    /// Somebody else has it.
    OnLoan,
    /// It is kept for somebody else.
    Held,
    /// It is not lent.
    NotForLoan,
    /// It goes with the kit it is in.
    InKit,
    /// The patron has as many books as they may.
    Limit,
    /// The patron, or their family, owes more than the library lets.
    Owes,
    /// The patron has a book late.
    Late,
    /// The patron has a restriction, or their enrolment ended.
    Blocked,
    /// Somebody of the staff has to look at it.
    Staff,
}

/// Why a loan was not renewed at a station.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotRenewed {
    /// It is not a loan of this patron.
    NotYours,
    /// It was renewed as many times as it may.
    TooMany,
    /// It is too soon.
    TooSoon,
    /// Somebody waits for it.
    Waited,
    /// What stops a loan, too.
    Lending(Why),
}

/// A book taken back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TakenBack {
    /// Its title.
    pub title: String,
    /// It goes to the staff and not to the return shelf.
    pub to_staff: bool,
}

/// Why a book was not taken back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotTaken {
    /// No Item has the barcode.
    Unknown,
    /// It is given back at another branch, of this name when it is known.
    Elsewhere(Option<String>),
    /// Somebody of the staff has to look at it.
    Staff,
}

impl From<CirculationDeskError> for NotTaken {
    fn from(_: CirculationDeskError) -> Self {
        Self::Staff
    }
}

impl Counter<'_> {
    fn item(&self, barcode: &str, now: &Zoned) -> Result<Option<SelfCheckItem>, AtStationError> {
        let barcode = barcode.trim();
        if barcode.is_empty() {
            return Ok(None);
        }
        Ok(self.items.item(barcode, now.date())?)
    }

    /// Whether a debt over the limit is the patron's to confirm here (item 20).
    fn lets_debt(&self, policy: &CirculationPolicy) -> bool {
        self.place == Place::OwnDevice && policy.own_device_with_debt().value
    }

    fn circulate(
        &self,
        patron: Option<PatronId>,
        command: CirculationCommand,
    ) -> Result<Result<CirculationOutput, CirculationRefusal>, AtStationError> {
        let act = StationAct::new(self.place, patron, command);
        match self.stations.at_station(act) {
            Ok(output) => Ok(Ok(output)),
            Err(AtStationError::Desk(CirculationDeskError::Refused(refusal))) => Ok(Err(refusal)),
            Err(error) => Err(error),
        }
    }

    /// Lends the Item with `barcode` to `patron`, once they accept what it costs (items 8 to
    /// 10).
    ///
    /// Koha: `opac/sco/sco-main.pl`, `op eq "checkout"`.
    ///
    /// # Errors
    ///
    /// The station does not do it any more, or storage failed.
    pub fn lend(
        &self,
        (patron, barcode): (PatronId, &str),
        accepted: Accepted,
        policy: &CirculationPolicy,
        now: &Zoned,
    ) -> Result<LendAnswer, AtStationError> {
        let Some(item) = self.item(barcode, now)? else {
            return Ok(LendAnswer::Refused {
                title: None,
                why: Why::Unknown,
            });
        };
        let refused = |why| {
            Ok(LendAnswer::Refused {
                title: Some(item.title.clone()),
                why,
            })
        };
        match (self.loans.borrower(item.id)?, &item.due) {
            (Some(borrower), Some(due)) if borrower == patron => {
                return Ok(LendAnswer::Yours(handed(&item, due.clone())));
            }
            (Some(_), _) if !policy.terminal_lends_lent_items().value => {
                return refused(Why::OnLoan);
            }
            _ => {}
        }
        let cost = self
            .loans
            .due_preview(patron, self.branch, Some(&item.barcode), now)?
            .and_then(|preview| preview.rental.total());
        // What it costs is asked only of a loan that nothing else stops, and the first answer is
        // the desk's own: nothing is written yet when it wants a confirmation.
        let request = CheckoutRequest {
            patron,
            barcode: item.barcode.clone(),
            desk: self.branch,
            on_site: false,
            confirmed: false,
            exception: None,
            keep_loan_period: false,
            later_in_list: false,
            chosen_due: None,
            automatic_renewal: false,
            at: now.clone(),
        };
        let checked = self.stations.would_lend(&request);
        let told = match checked {
            Ok(()) => None,
            Err(CirculationDeskError::Refused(CirculationRefusal::Checkout(
                CheckoutRefusal::NeedsConfirmation(asked),
            ))) => match confirmed(&asked, policy, self.lets_debt(policy)) {
                Ok(told) => Some(told),
                Err(why) => return refused(why),
            },
            Err(CirculationDeskError::Refused(refusal)) => {
                return refused(why_not(&refusal, policy));
            }
            Err(error) => return Err(error.into()),
        };
        // Something was asked, which these confirm.
        let confirmed = told.is_some();
        let told = told.unwrap_or_default();
        if told.debt && !accepted.debt {
            return Ok(LendAnswer::WithDebt {
                barcode: item.barcode,
                title: item.title,
                amount: cost,
            });
        }
        if let Some(amount) = cost
            && accepted.cost != Some(amount)
        {
            return Ok(LendAnswer::Costs {
                barcode: item.barcode,
                title: item.title,
                amount,
            });
        }
        let command = CirculationCommand::CheckoutAtTerminal(CheckoutRequest {
            confirmed,
            ..request
        });
        match self.circulate(Some(patron), command)? {
            Ok(CirculationOutput::CheckedOut(loan)) => Ok(LendAnswer::Lent {
                book: handed(&item, loan.due),
                shorter: told.shorter,
                had_before: told.had_before,
            }),
            Ok(_) => refused(Why::Staff),
            Err(refusal) => refused(why_not(&refusal, policy)),
        }
    }

    /// Lends several Items read in one go, each as [`Counter::lend`] does, with what the patron
    /// accepts to pay for it (item 8a). One that is refused stops none of the others.
    ///
    /// Koha: `opac/sco/sco-main.pl` with `SCOBatchCheckoutsValidCategories`.
    ///
    /// # Errors
    ///
    /// The station does not do it any more, or storage failed. What was lent stays lent.
    pub fn lend_several(
        &self,
        patron: PatronId,
        reads: &[(String, Option<Money>)],
        policy: &CirculationPolicy,
        now: &Zoned,
    ) -> Result<Vec<(String, LendAnswer)>, AtStationError> {
        reads
            .iter()
            .map(|(barcode, accepted)| {
                let accepted = Accepted {
                    cost: *accepted,
                    debt: false,
                };
                let answer = self.lend((patron, barcode), accepted, policy, now)?;
                Ok((barcode.clone(), answer))
            })
            .collect()
    }

    /// Renews the loan of the Item with `barcode`, which must be of `patron` (item 11).
    ///
    /// # Errors
    ///
    /// The station does not do it any more, or storage failed.
    pub fn renew(
        &self,
        (patron, barcode): (PatronId, &str),
        now: &Zoned,
    ) -> Result<Result<Handed, NotRenewed>, AtStationError> {
        let Some(item) = self.item(barcode, now)? else {
            return Ok(Err(NotRenewed::NotYours));
        };
        if self.loans.borrower(item.id)? != Some(patron) {
            return Ok(Err(NotRenewed::NotYours));
        }
        let command = CirculationCommand::Renew(RenewRequest {
            barcode: item.barcode.clone(),
            override_limit: false,
            exception: None,
            desk: Some(self.branch),
            at: now.clone(),
            by_patron: None,
            as_shown: None,
            self_check: true,
            through_api: false,
            at_desk: false,
            chosen_due: None,
        });
        Ok(match self.circulate(Some(patron), command)? {
            Ok(CirculationOutput::Renewed(renewed)) => Ok(handed(&item, renewed.due)),
            Err(CirculationRefusal::Renew(refusal)) => Err(not_renewed(&refusal)),
            Ok(_) | Err(_) => Err(NotRenewed::Lending(Why::Staff)),
        })
    }

    /// Takes the Item with `barcode` back, whoever had it (item 12).
    ///
    /// Koha: `opac/sci/sci-main.pl`.
    ///
    /// # Errors
    ///
    /// The station does not do it any more, or storage failed.
    pub fn take_back(
        &self,
        barcode: &str,
        now: &Zoned,
    ) -> Result<Result<TakenBack, NotTaken>, AtStationError> {
        let Some(item) = self.item(barcode, now)? else {
            return Ok(Err(NotTaken::Unknown));
        };
        let command = CirculationCommand::Checkin(CheckinRequest {
            barcode: item.barcode.clone(),
            desk: self.branch,
            at: now.clone(),
            returned: None,
            at_desk: false,
            parts_checked: false,
            fill_hold: false,
            branch_desk: None,
        });
        Ok(match self.circulate(None, command)? {
            Ok(CirculationOutput::CheckedIn(done)) => Ok(TakenBack {
                title: item.title,
                to_staff: goes_to_staff(&done),
            }),
            Err(CirculationRefusal::Checkin(
                CheckinRefusal::ReturnElsewhere(to) | CheckinRefusal::TransferLimit(to),
            )) => Err(NotTaken::Elsewhere(self.items.branch_name(to)?)),
            Ok(_) | Err(_) => Err(NotTaken::Staff),
        })
    }

    /// The Items `patron` has, for the list of item 11.
    ///
    /// # Errors
    ///
    /// Storage failed.
    pub fn renewable(
        &self,
        patron: PatronId,
        now: &Zoned,
    ) -> Result<Vec<(crate::loans::PatronLoan, bool)>, AtStationError> {
        let held: Vec<ItemId> = self.loans.loans_held_by_others(patron, now)?;
        let loans = self.loans.loans(patron, Some(self.branch), now.date())?;
        Ok(loans
            .into_iter()
            .map(|loan| {
                let renews = loan.renewals_left > 0
                    && !loan.on_site
                    && !held.contains(&loan.item)
                    && loan.renewable_from.as_ref().is_none_or(|from| from <= now);
                (loan, renews)
            })
            .collect())
    }
}

fn handed(item: &SelfCheckItem, due: Zoned) -> Handed {
    Handed {
        barcode: item.barcode.clone(),
        title: item.title.clone(),
        due,
    }
}

/// What a checkout that goes on tells the patron.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Told {
    shorter: bool,
    had_before: bool,
    /// The patron owes more than the limit, and may confirm it.
    debt: bool,
}

/// Whether what the desk asks to confirm only tells something, or is what the patron answers,
/// as at a terminal; anything else is for the staff (item 8).
fn confirmed(asked: &[Confirm], policy: &CirculationPolicy, lets_debt: bool) -> Result<Told, Why> {
    let mut told = Told::default();
    for confirm in asked {
        match confirm {
            // What it costs has its own question (item 9).
            Confirm::RentalFee { .. } => {}
            Confirm::Held(held) if policy.terminal_lends_held_items().value.lends(*held) => {}
            Confirm::IssuedToAnother | Confirm::WithPartner
                if policy.terminal_lends_lent_items().value => {}
            Confirm::HighHolds { .. } => told.shorter = true,
            Confirm::PreviousLoan { .. } => told.had_before = true,
            Confirm::Held(_) | Confirm::Booked { .. } => return Err(Why::Held),
            Confirm::IssuedToAnother | Confirm::WithPartner => return Err(Why::OnLoan),
            Confirm::Debt(_) | Confirm::GuaranteesDebt(_) | Confirm::FamilyDebt(_) if lets_debt => {
                told.debt = true;
            }
            Confirm::Debt(_) | Confirm::GuaranteesDebt(_) | Confirm::FamilyDebt(_) => {
                return Err(Why::Owes);
            }
            Confirm::Overdue(_) => return Err(Why::Late),
            Confirm::TooMany(_) | Confirm::PatronCannotBorrow => return Err(Why::Limit),
            Confirm::NotForLoan(_) => return Err(Why::NotForLoan),
            _ => return Err(Why::Staff),
        }
    }
    Ok(told)
}

/// Why the desk refused the checkout.
fn why_not(refusal: &CirculationRefusal, policy: &CirculationPolicy) -> Why {
    let CirculationRefusal::Checkout(refusal) = refusal else {
        return Why::Staff;
    };
    match refusal {
        CheckoutRefusal::UnknownBarcode => Why::Unknown,
        CheckoutRefusal::OnLoan => Why::OnLoan,
        CheckoutRefusal::InKit(_) => Why::InKit,
        CheckoutRefusal::Impossible(reasons) => reasons.first().map_or(Why::Staff, impossible),
        CheckoutRefusal::NeedsConfirmation(asked) => {
            confirmed(asked, policy, false).err().unwrap_or(Why::Staff)
        }
        _ => Why::Staff,
    }
}

const fn impossible(reason: &Impossible) -> Why {
    match reason {
        Impossible::Suspended(_) | Impossible::Restricted | Impossible::PatronExpired(_) => {
            Why::Blocked
        }
        Impossible::Overdue(_) => Why::Late,
        Impossible::GuaranteesDebt(_) | Impossible::FamilyDebt(_) | Impossible::Debt(_) => {
            Why::Owes
        }
        Impossible::TooMany(_) => Why::Limit,
        Impossible::NotForLoan(_) | Impossible::Withdrawn => Why::NotForLoan,
        Impossible::Held { .. } | Impossible::CameForAnother => Why::Held,
        Impossible::ReturnElsewhere { .. }
        | Impossible::OtherBranchItem { .. }
        | Impossible::TooYoung(_) => Why::Staff,
    }
}

const fn not_renewed(refusal: &RenewRefusal) -> NotRenewed {
    match refusal {
        RenewRefusal::UnknownBarcode | RenewRefusal::NotOnLoan => NotRenewed::NotYours,
        RenewRefusal::Expired { .. } | RenewRefusal::Restricted => {
            NotRenewed::Lending(Why::Blocked)
        }
        RenewRefusal::Refused(refusal) => match refusal {
            RenewalRefusal::TooMany { .. } | RenewalRefusal::NoMoreTime { .. } => {
                NotRenewed::TooMany
            }
            RenewalRefusal::TooSoon { .. } => NotRenewed::TooSoon,
            RenewalRefusal::OnHold | RenewalRefusal::Recalled | RenewalRefusal::Booked { .. } => {
                NotRenewed::Waited
            }
            RenewalRefusal::Restricted { .. } => NotRenewed::Lending(Why::Blocked),
            RenewalRefusal::Overdue { .. } => NotRenewed::Lending(Why::Late),
            RenewalRefusal::TooMuchOwing { .. } => NotRenewed::Lending(Why::Owes),
            _ => NotRenewed::Lending(Why::Staff),
        },
        _ => NotRenewed::Lending(Why::Staff),
    }
}

/// Whether the book is for the staff to deal with, and not for the return shelf.
fn goes_to_staff(done: &CheckedIn) -> bool {
    done.hold.is_some()
        || done.set_aside.is_some()
        || done.booked.is_some()
        || done.in_kit.is_some()
        || done.partner_book.is_some()
        || done.withdrawn
        || !matches!(done.destination, Destination::Stays)
}
