//! Asks the tax office, through a provider, whether an invoice is genuine: 发票查验.

use http::{Request, Response};
use jiff::civil::Date;
use serde_json::Value;

use crate::error::Error;
use crate::invoice::{Invoice, Kind, Leg, Line, Party, Rate, Trip, day, decimal, fen, rate};
use crate::online::{Answer, Call, list, text};
use crate::read::time;

/// What the tax office has.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Checked {
    /// The invoice as it stands there: compare it with the one you were given, see [`Invoice::differs`].
    pub invoice: Invoice,
    /// Whether it still counts.
    pub state: State,
}

/// Whether an invoice still counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum State {
    /// It does.
    Valid,
    /// 作废: it was cancelled on the day it was made or soon after.
    Cancelled,
    /// 红冲: another one takes all of it back.
    Reversed,
    /// 部分红冲: another one takes a part of it back.
    PartlyReversed,
}

/// Somebody who can ask the tax office.
///
/// One function says what to send, the other what the answer means. Nothing is sent from here.
pub trait Checker {
    /// Asks for an invoice. It needs the number, the day, and the code of an older one; then an amount or the check code, as the kind
    /// demands: give what [`crate::read_invoice`] or [`crate::invoice_from_code`] found.
    fn check(&self, invoice: &Invoice, call: &Call) -> Result<Request<Vec<u8>>, Error>;
    /// What the answer to [`Checker::check`] means.
    fn checked(&self, answer: &Response<Vec<u8>>) -> Answer<Checked>;
}

impl Invoice {
    /// What is not the same in another one, of all that both have: `kind`, `number`, `code`, `date`, `net`, `tax`, `total`, `buyer`,
    /// `buyer_number`, `seller`, `seller_number`. Compare what you were given with what the tax office has.
    pub fn differs(&self, other: &Self) -> Vec<&'static str> {
        let mut out = Vec::new();
        // Some print the wide form of a bracket, some the narrow one.
        let tidy = |text: &str| -> String {
            let narrow = |c: char| match c {
                '（' => '(',
                '）' => ')',
                _ => c.to_ascii_uppercase(),
            };
            text.chars()
                .filter(|c| !c.is_whitespace())
                .map(narrow)
                .collect()
        };
        for (name, one, two) in [
            ("number", &self.number, &other.number),
            ("code", &self.code, &other.code),
            ("buyer", &self.buyer.name, &other.buyer.name),
            (
                "buyer_number",
                &self.buyer.tax_number,
                &other.buyer.tax_number,
            ),
            ("seller", &self.seller.name, &other.seller.name),
            (
                "seller_number",
                &self.seller.tax_number,
                &other.seller.tax_number,
            ),
        ] {
            let (one, two) = (tidy(one), tidy(two));
            // What is hidden behind stars may be anything.
            let same = one.chars().count() == two.chars().count()
                && one
                    .chars()
                    .zip(two.chars())
                    .all(|(a, b)| a == b || a == '*' || b == '*');
            if !one.is_empty() && !two.is_empty() && !same {
                out.push(name);
            }
        }
        // One for a motorway is an ordinary one, and not all say so.
        let kind = |k: Kind| if k == Kind::Toll { Kind::Ordinary } else { k };
        let (one, two) = (kind(self.kind), kind(other.kind));
        if one != two && one != Kind::Unknown && two != Kind::Unknown {
            out.push("kind");
        }
        for (name, one, two) in [
            ("net", self.net, other.net),
            ("tax", self.tax, other.tax),
            ("total", self.total, other.total),
        ] {
            if one.zip(two).is_some_and(|(a, b)| a != b) {
                out.push(name);
            }
        }
        if self.date.zip(other.date).is_some_and(|(a, b)| a != b) {
            out.push("date");
        }
        out
    }
}

/// What the providers want to know of an invoice.
pub(crate) struct Facts<'a> {
    pub code: &'a str,
    pub number: &'a str,
    pub date: Date,
    /// The one the kind demands, in yuan; empty if there is none.
    pub amount: String,
    /// The last six of the check code; empty if there is none.
    pub last: &'a str,
}

pub(crate) fn facts(invoice: &Invoice) -> Result<Facts<'_>, Error> {
    let digits = |text: &str| text.bytes().all(|b| b.is_ascii_digit());
    let (number, code) = (invoice.number.as_str(), invoice.code.as_str());
    let long = number.len() == 20;
    if !digits(number) || !long && number.len() != 8 {
        return Err(Error::BadField("number"));
    }
    if !digits(code) || !long && !matches!(code.len(), 10 | 12) {
        return Err(Error::BadField("code"));
    }
    let date = invoice.date.ok_or(Error::BadField("date"))?;
    // With tax for those with 20 digits and for used cars, without for the others.
    let amount = if long || invoice.kind == Kind::UsedVehicle {
        invoice.total
    } else {
        invoice.net
    };
    let check = invoice.check_code.as_str();
    let last = check.len().checked_sub(6).and_then(|at| check.get(at..));
    let last = last.filter(|l| digits(l)).unwrap_or_default();
    // An ordinary one is known by its check code, the others by the amount: every question costs money, so none is asked in vain.
    let by_code = !long && matches!(invoice.kind, Kind::Ordinary | Kind::Toll);
    if by_code && last.is_empty() {
        return Err(Error::BadField("check_code"));
    }
    if !by_code && amount.is_none() && (invoice.kind != Kind::Unknown || last.is_empty()) {
        return Err(Error::BadField(
            if long || invoice.kind == Kind::UsedVehicle {
                "total"
            } else {
                "net"
            },
        ));
    }
    Ok(Facts {
        code,
        number,
        date,
        amount: amount.map(yuan).unwrap_or_default(),
        last,
    })
}

/// An amount as decimal text.
pub(crate) fn yuan(fen: i64) -> String {
    let less = if fen < 0 { "-" } else { "" };
    let all = fen.unsigned_abs();
    format!("{less}{}.{:02}", all / 100, all % 100)
}

/// Whether an answer says enough to compare: without a day and an amount everything would seem to be right.
pub(crate) fn whole(found: &Invoice) -> bool {
    !found.number.is_empty() && found.date.is_some() && found.total.or(found.net).is_some()
}

/// The names a provider gives to what an invoice says, in the order of the fields.
pub(crate) struct Names {
    pub code: &'static str,
    pub number: &'static str,
    pub date: &'static str,
    pub check: &'static str,
    pub money: [&'static str; 3],
    pub note: &'static str,
    /// Name, tax number, address and bank.
    pub seller: [&'static str; 4],
    pub buyer: [&'static str; 4],
    pub lines: &'static str,
    /// Name, kind, unit, quantity, price, amount, rate, tax, tax code.
    pub line: [&'static str; 9],
}

pub(crate) fn invoice(value: &Value, names: &Names) -> Invoice {
    let party = |[name, number, address, bank]: [&str; 4]| Party {
        name: text(value, name),
        tax_number: text(value, number),
        address: text(value, address),
        bank: text(value, bank),
        ..Party::default()
    };
    let money = names.money.map(|n| fen(&text(value, n)));
    let line = |one: &Value| {
        let [
            name,
            spec,
            unit,
            quantity,
            price,
            amount,
            percent,
            tax,
            code,
        ] = names.line;
        Line {
            name: text(one, name),
            spec: text(one, spec),
            unit: text(one, unit),
            quantity: decimal(&text(one, quantity)).unwrap_or_default(),
            price: decimal(&text(one, price)).unwrap_or_default(),
            amount: fen(&text(one, amount)),
            rate: rate(&text(one, percent)),
            tax: fen(&text(one, tax)),
            tax_code: Some(text(one, code))
                .filter(|c| c.len() == 19)
                .unwrap_or_default(),
        }
    };
    let [net, tax, total] = money;
    Invoice {
        code: text(value, names.code),
        number: text(value, names.number),
        date: day(&text(value, names.date)),
        check_code: text(value, names.check),
        net,
        tax,
        total,
        red: total.or(net).is_some_and(|t| t < 0),
        note: text(value, names.note),
        seller: party(names.seller),
        buyer: party(names.buyer),
        lines: list(value, names.lines).iter().map(line).collect(),
        ..Invoice::default()
    }
}

/// The ticket Tencent gives by rail.
pub(crate) fn rail(value: &Value) -> Trip {
    let of = |name: &str| text(value, name);
    Trip {
        passenger: of("PassengerName"),
        id: of("PassengerNo"),
        ticket: of("ElectronicNumber"),
        fare: fen(&of("Total")),
        remark: if of("ServiceType") == "0" {
            "退票".to_owned()
        } else {
            String::new()
        },
        legs: vec![Leg {
            from: of("StationGetOn"),
            to: of("StationGetOff"),
            number: of("TrainNumber"),
            date: day(&of("DateGetOn")),
            time: time(&of("TimeGetOn")),
            seat: format!("{}{}", of("TrainCabin"), of("Seat")),
            class: of("SeatType"),
            ..Leg::default()
        }],
        ..Trip::default()
    }
}

/// The ticket Tencent gives by air.
pub(crate) fn air(value: &Value) -> Trip {
    let of = |name: &str| text(value, name);
    let leg = |one: &Value| Leg {
        from: text(one, "StationGetOn"),
        to: text(one, "StationGetOff"),
        number: text(one, "FlightNumber"),
        carrier: text(one, "Carrier"),
        date: day(&text(one, "FlightDate")),
        time: time(&text(one, "DepartureTime")),
        class: text(one, "SeatLevel"),
        ..Leg::default()
    };
    Trip {
        passenger: of("PassengerName"),
        id: of("PassengerNo"),
        ticket: of("ElectronicNumber"),
        fare: fen(&of("Fare")),
        fuel: fen(&of("FuelSurcharge")),
        fund: fen(&of("DevelopmentFund")),
        legs: list(value, "ElectronicAirTransportDetails")
            .iter()
            .map(leg)
            .collect(),
        ..Trip::default()
    }
}

/// A rate that is told by a number of its own: 1 and 2 are no tax at all.
pub(crate) fn no_tax(invoice: &mut Invoice, mark: &str) {
    let rate = match mark {
        "1" => Rate::Exempt,
        "2" => Rate::Untaxed,
        _ => return,
    };
    for line in &mut invoice.lines {
        line.rate = Some(rate.clone());
    }
}
