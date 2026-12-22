//! What an invoice says, whatever it was read from, and whether it can be so.

use jiff::civil::{Date, Time};

use crate::error::Error;
use crate::ids::tax_number;
use crate::money::{in_words, of_words};

/// An invoice: 发票. A text that is empty and an amount that is `None` were not there.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Invoice {
    /// What kind it is.
    pub kind: Kind,
    /// 发票代码, 10 or 12 digits: only older ones have it.
    pub code: String,
    /// 发票号码: 20 digits, or 8 of an older one.
    pub number: String,
    /// The day it was issued.
    pub date: Option<Date>,
    /// Whether it takes back another one: 红字发票. Its amounts are below zero.
    pub red: bool,
    /// The number of the one it takes back, if it says so.
    pub replaces: String,
    /// 校验码: 20 digits an older one is checked by.
    pub check_code: String,
    /// Who sells.
    pub seller: Party,
    /// Who buys.
    pub buyer: Party,
    /// The sum without tax, in fen.
    pub net: Option<i64>,
    /// The tax, in fen.
    pub tax: Option<i64>,
    /// The sum with tax, in fen.
    pub total: Option<i64>,
    /// The sum with tax in words, as it stands there.
    pub words: String,
    /// What was sold. Older ones with a long list have a single line that says so.
    pub lines: Vec<Line>,
    /// 备注.
    pub note: String,
    /// 开票人.
    pub drawer: String,
    /// 收款人.
    pub payee: String,
    /// 复核人.
    pub reviewer: String,
    /// The journey, for a ticket by rail or by air.
    pub trip: Option<Trip>,
    /// What else the file has for special trades, as building sites, cargo and rents, by the names of the tax office.
    pub more: Vec<(String, String)>,
}

/// What kind of invoice it is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Kind {
    /// 增值税专用发票, on paper or not.
    Special,
    /// 普通发票, on paper or not.
    Ordinary,
    /// 通行费发票, for a motorway.
    Toll,
    /// 铁路电子客票.
    Rail,
    /// 航空运输电子客票行程单.
    Air,
    /// 机动车销售统一发票.
    Vehicle,
    /// 二手车销售统一发票.
    UsedVehicle,
    /// It does not say.
    #[default]
    Unknown,
}

/// One side of an invoice.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Party {
    /// The name.
    pub name: String,
    /// 纳税人识别号, as it stands there: some digits may be `*`, and a person often has none.
    pub tax_number: String,
    /// The address, with the phone behind it on older ones.
    pub address: String,
    /// The phone, if it stands alone.
    pub phone: String,
    /// The bank, with the account behind it on older ones.
    pub bank: String,
    /// The account, if it stands alone.
    pub account: String,
}

/// One line of an invoice.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Line {
    /// The name, as `*餐饮服务*餐费`.
    pub name: String,
    /// 规格型号.
    pub spec: String,
    /// 单位.
    pub unit: String,
    /// How many, as decimal text.
    pub quantity: String,
    /// The price of one without tax, as decimal text of up to 13 places.
    pub price: String,
    /// The amount without tax, in fen. Below zero for a discount.
    pub amount: Option<i64>,
    /// 税率 or 征收率.
    pub rate: Option<Rate>,
    /// The tax, in fen.
    pub tax: Option<i64>,
    /// 税收分类编码: 19 digits.
    pub tax_code: String,
}

/// How much tax is on a line.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Rate {
    /// So many percent, as decimal text: `13`, `1.5`.
    Percent(String),
    /// 免税.
    Exempt,
    /// 不征税.
    Untaxed,
    /// Anything else, as it stands there, such as `***`.
    Other(String),
}

/// A journey.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Trip {
    /// Who travels.
    pub passenger: String,
    /// The number of their identity card, some digits of it as `*`.
    pub id: String,
    /// 电子客票号.
    pub ticket: String,
    /// One for each train or flight.
    pub legs: Vec<Leg>,
    /// 票价, in fen: by rail with tax, by air without.
    pub fare: Option<i64>,
    /// 燃油附加费, in fen.
    pub fuel: Option<i64>,
    /// 民航发展基金, in fen.
    pub fund: Option<i64>,
    /// What was given back, in fen.
    pub refunded: Option<i64>,
    /// Whether the ticket was changed or given back, as it stands there: `始发改签`, `退票`.
    pub remark: String,
}

/// One train or flight.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Leg {
    /// From where.
    pub from: String,
    /// To where.
    pub to: String,
    /// `G256` or `MF8548`.
    pub number: String,
    /// The airline.
    pub carrier: String,
    /// The day.
    pub date: Option<Date>,
    /// When it leaves.
    pub time: Option<Time>,
    /// `06车13D号`.
    pub seat: String,
    /// `二等座`, or the letter of the class in a plane.
    pub class: String,
}

/// Something in an invoice that does not fit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Doubt {
    /// It is not there: `number`, `date`, `total`, `buyer`, `seller`, `net`.
    Missing(&'static str),
    /// 发票号码 or 发票代码 has not the digits it should have.
    Number,
    /// 纳税人识别号 of the buyer is none.
    Buyer,
    /// 纳税人识别号 of the seller is none.
    Seller,
    /// The amounts of the lines are not the sum without tax.
    Net,
    /// The taxes of the lines are not the tax.
    Tax,
    /// Both together are not the sum with tax.
    Total,
    /// The words say another amount.
    Words,
    /// The tax of a line is not its amount by its rate: which line, from 0.
    LineTax(usize),
    /// The amount of a line is not its price by its quantity: which line, from 0.
    LineAmount(usize),
}

impl Doubt {
    /// What it is called: never changes once published.
    pub fn code(self) -> &'static str {
        match self {
            Self::Missing(_) => "missing",
            Self::Number => "number",
            Self::Buyer => "buyer",
            Self::Seller => "seller",
            Self::Net => "net",
            Self::Tax => "tax",
            Self::Total => "total",
            Self::Words => "words",
            Self::LineTax(_) => "line_tax",
            Self::LineAmount(_) => "line_amount",
        }
    }
}

impl Invoice {
    /// What does not fit in it. Nothing does not mean that it is genuine: only the tax office knows that.
    pub fn doubts(&self) -> Vec<Doubt> {
        let mut out = Vec::new();
        let ticket = matches!(self.kind, Kind::Rail | Kind::Air | Kind::UsedVehicle);
        for (missing, name) in [
            (self.number.is_empty(), "number"),
            (self.date.is_none(), "date"),
            (self.total.is_none(), "total"),
            (self.buyer.name.is_empty(), "buyer"),
            // A train ticket does not say who sells it.
            (
                self.seller.name.is_empty() && self.kind != Kind::Rail,
                "seller",
            ),
            // Without it nothing says that the sum with tax was read rightly.
            (self.net.is_none() && !ticket, "net"),
        ] {
            if missing {
                out.push(Doubt::Missing(name));
            }
        }
        let digits = |text: &str| text.bytes().all(|b| b.is_ascii_digit());
        let whole = match self.number.len() {
            0 => true,
            8 => matches!(self.code.len(), 10 | 12),
            20 => self.code.is_empty(),
            _ => false,
        };
        if !whole || !digits(&self.number) || !digits(&self.code) {
            out.push(Doubt::Number);
        }
        for (party, doubt) in [(&self.buyer, Doubt::Buyer), (&self.seller, Doubt::Seller)] {
            let number = &party.tax_number;
            if !number.is_empty() && !number.contains('*') && tax_number(number).is_err() {
                out.push(doubt);
            }
        }
        let sum = |of: fn(&Line) -> Option<i64>| {
            let all = self.lines.iter().map(|l| of(l).unwrap_or(0));
            all.fold(0_i64, i64::saturating_add)
        };
        let differ = |a: Option<i64>, b: i64| a.is_some_and(|a| a != b);
        if !self.lines.is_empty() {
            if differ(self.net, sum(|l| l.amount)) {
                out.push(Doubt::Net);
            }
            if differ(self.tax, sum(|l| l.tax)) {
                out.push(Doubt::Tax);
            }
        }
        if let (Some(net), Some(total)) = (self.net, self.total)
            && net.saturating_add(self.tax.unwrap_or(0)) != total
        {
            out.push(Doubt::Total);
        }
        if !self.words.is_empty() {
            // A red one says so before the words or leaves it out.
            let words = of_words(&self.words).ok();
            let same = |total: i64| {
                words.is_some_and(|w| w == total || self.red && w == total.wrapping_neg())
            };
            if self.total.is_some_and(|total| !same(total)) {
                out.push(Doubt::Words);
            }
        }
        for (i, line) in self.lines.iter().enumerate() {
            let Some(amount) = line.amount else { continue };
            // Plenty for amounts: they are only compared, never kept.
            let of = |text: &str| text.parse::<f64>().ok();
            let near = |a: f64, b: i64, by: f64| (a - b as f64).abs() <= by;
            if let (Some(Rate::Percent(rate)), Some(tax)) = (&line.rate, line.tax)
                && let Some(rate) = of(rate)
                && !near(amount as f64 * rate / 100.0, tax, 6.0)
            {
                out.push(Doubt::LineTax(i));
            }
            if let (Some(quantity), Some(price)) = (of(&line.quantity), of(&line.price))
                && !near(
                    quantity * price * 100.0,
                    amount,
                    1.5 + amount.unsigned_abs() as f64 / 1e9,
                )
            {
                out.push(Doubt::LineAmount(i));
            }
        }
        out
    }
}

/// Percent as thousandths of a percent, so that nothing is lost. None if no rate can be so: there is 0, and there are some from 0.5 to 17.
/// Who writes 0.13 means 13.
fn thousandths(percent: &str) -> Option<i64> {
    let percent = decimal(percent)?;
    let (whole, part) = percent.split_once('.').unwrap_or((&percent, ""));
    let part = part.trim_end_matches('0');
    if part.len() > 3 || whole.starts_with('-') || whole.len() > 3 {
        return None;
    }
    let all = format!("{whole}{part:0<3}").parse().ok()?;
    (all == 0 || (500..=20_000).contains(&all)).then_some(all)
}

/// 13 is 0.13.
#[cfg(feature = "baiwang")]
pub(crate) fn part_of_one(percent: &str) -> Option<String> {
    let all = format!("{:06}", thousandths(percent)?);
    let (whole, part) = all.split_at(1);
    let part = part.trim_end_matches('0');
    let point = if part.is_empty() { "" } else { "." };
    Some(format!("{whole}{point}{part}"))
}

/// `a * b / c` to the nearest, half away from zero.
fn share(a: i64, b: i64, c: i64) -> i64 {
    let (a, b, c) = (i128::from(a), i128::from(b), i128::from(c));
    let twice = a * b * 2;
    let round = if twice < 0 { -c } else { c };
    // No larger than `a`, as `b` is never larger than `c`.
    i64::try_from((twice + round) / (c * 2)).unwrap_or(0)
}

/// Splits an amount with tax, in fen, into the one without tax and the tax. `None` if the rate is no number that can be.
///
/// ```
/// use china::{Rate, split_tax};
///
/// // 113.00 yuan with 13%.
/// assert_eq!(split_tax(11300, &Rate::Percent("13".into())), Some((10000, 1300)));
/// assert_eq!(split_tax(11300, &Rate::Exempt), Some((11300, 0)));
/// ```
pub fn split_tax(total: i64, rate: &Rate) -> Option<(i64, i64)> {
    let tax = match rate {
        Rate::Percent(percent) => {
            let rate = thousandths(percent)?;
            share(total, rate, 100_000 + rate)
        }
        Rate::Exempt | Rate::Untaxed => 0,
        Rate::Other(_) => return None,
    };
    Some((total - tax, tax))
}

impl Invoice {
    /// Puts in the tax of every line that has an amount and a rate but no tax, then the three sums and the words.
    /// It is an error, and nothing is changed, if a line has no amount, or no rate to reckon with.
    pub fn add_up(&mut self) -> Result<(), Error> {
        let mut taxes = Vec::with_capacity(self.lines.len());
        let (mut net, mut tax) = (0_i64, 0_i64);
        for (i, line) in self.lines.iter().enumerate() {
            let amount = line.amount.ok_or(Error::BadLine(i, "amount"))?;
            let own = match (line.tax, &line.rate) {
                (Some(tax), _) => tax,
                (None, Some(Rate::Percent(percent))) => {
                    let rate = thousandths(percent).ok_or(Error::BadLine(i, "rate"))?;
                    share(amount, rate, 100_000)
                }
                (None, Some(Rate::Exempt | Rate::Untaxed)) => 0,
                (None, _) => return Err(Error::BadLine(i, "rate")),
            };
            taxes.push(own);
            net = net.checked_add(amount).ok_or(Error::TooLarge)?;
            tax = tax.checked_add(own).ok_or(Error::TooLarge)?;
        }
        let total = net.checked_add(tax).ok_or(Error::TooLarge)?;
        for (line, own) in self.lines.iter_mut().zip(taxes) {
            line.tax = Some(own);
        }
        (self.net, self.tax, self.total) = (Some(net), Some(tax), Some(total));
        self.words = in_words(total);
        self.red = total < 0;
        Ok(())
    }
}

/// Reads the text of the QR code in the corner of an invoice: number, day, and one amount.
///
/// ```
/// let invoice = china::invoice_from_code("01,10,033002200211,99934328,9.91,20220901,64484022470182298515,1A2B,")?;
/// assert_eq!(invoice.number, "99934328");
/// assert_eq!(invoice.net, Some(991));
/// # Ok::<(), china::Error>(())
/// ```
pub fn invoice_from_code(text: &str) -> Result<Invoice, Error> {
    let parts: Vec<&str> = text.trim().split(',').map(str::trim).collect();
    let ["01", kind, code, number, amount, date, rest @ ..] = parts.as_slice() else {
        return Err(Error::NotInvoice);
    };
    let digits = |text: &str| text.bytes().all(|b| b.is_ascii_digit());
    if !digits(number) || !digits(code) || !matches!(number.len(), 8 | 20) {
        return Err(Error::NotInvoice);
    }
    let amount = Some(fen(amount).ok_or(Error::Damaged)?);
    let long = number.len() == 20;
    Ok(Invoice {
        kind: kind_of_code(kind),
        code: (*code).to_owned(),
        number: (*number).to_owned(),
        date: Some(day(date).ok_or(Error::Damaged)?),
        red: amount.is_some_and(|a| a < 0),
        // Older ones have the sum without tax in it, those with 20 digits the one with tax.
        net: amount.filter(|_| !long),
        total: amount.filter(|_| long),
        check_code: rest.first().map_or(String::new(), |c| (*c).to_owned()),
        ..Invoice::default()
    })
}

/// The kinds as the QR code and those who check invoices number them.
pub(crate) fn kind_of_code(code: &str) -> Kind {
    match code {
        "01" | "08" | "20" | "31" | "85" => Kind::Special,
        "04" | "10" | "11" | "32" | "86" => Kind::Ordinary,
        "14" => Kind::Toll,
        "03" | "83" | "87" => Kind::Vehicle,
        "15" | "84" => Kind::UsedVehicle,
        "51" => Kind::Rail,
        "61" => Kind::Air,
        _ => Kind::Unknown,
    }
}

/// The kind by the title of the paper.
pub(crate) fn kind_of_title(title: &str) -> Kind {
    [
        ("铁路电子客票", Kind::Rail),
        ("行程单", Kind::Air),
        ("二手车销售", Kind::UsedVehicle),
        ("机动车销售", Kind::Vehicle),
        ("通行费", Kind::Toll),
        ("专用发票", Kind::Special),
        ("普通发票", Kind::Ordinary),
    ]
    .iter()
    .find(|(name, _)| title.contains(name))
    .map_or(Kind::Unknown, |(_, kind)| *kind)
}

/// The kind by 发票代码, where nothing else says it.
pub(crate) fn kind_of_number(code: &str) -> Kind {
    match (code.len(), code.get(10..), code.get(7..8)) {
        (12, Some("13"), _) => Kind::Special,
        (12, Some("12"), _) => Kind::Toll,
        (12, Some("04" | "05" | "06" | "07" | "11"), _) if code.starts_with('0') => Kind::Ordinary,
        (10, _, Some("1" | "5")) => Kind::Special,
        (10, _, Some("3" | "6")) => Kind::Ordinary,
        _ => Kind::Unknown,
    }
}

/// A day in any of the ways invoices write it, with a time behind it or not.
pub(crate) fn day(text: &str) -> Option<Date> {
    let mut parts = text
        .split(|c: char| !c.is_ascii_digit())
        .filter(|p| !p.is_empty());
    let first = parts.next()?;
    if first.len() >= 8 {
        let part = |from, to| first.get(from..to);
        return Date::new(
            part(0, 4)?.parse().ok()?,
            part(4, 6)?.parse().ok()?,
            part(6, 8)?.parse().ok()?,
        )
        .ok();
    }
    let year = first.parse().ok().filter(|y| *y > 1900)?;
    Date::new(
        year,
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
    )
    .ok()
}

/// A decimal number without `¥`, commas and spaces; `1.0E7` as Java writes it is written out.
pub(crate) fn decimal(text: &str) -> Option<String> {
    let clean: String = text
        .chars()
        .filter(|c| !c.is_whitespace() && !matches!(c, '¥' | '￥' | ',' | '，'))
        .map(|c| if c == '－' { '-' } else { c })
        .collect();
    let (number, tens) = match clean.split_once(['E', 'e']) {
        Some((number, tens)) => (number, tens.parse::<i32>().ok()?),
        None => (clean.as_str(), 0),
    };
    let (less, number) = match number.strip_prefix('-') {
        Some(rest) => ("-", rest),
        None => ("", number.strip_prefix('+').unwrap_or(number)),
    };
    let (whole, part) = number.split_once('.').unwrap_or((number, ""));
    let digits = |text: &str| text.bytes().all(|b| b.is_ascii_digit());
    if !digits(whole) || !digits(part) || whole.is_empty() && part.is_empty() || number.len() > 40 {
        return None;
    }
    if tens == 0 {
        let whole = if whole.is_empty() { "0" } else { whole };
        let point = if part.is_empty() { "" } else { "." };
        return Some(format!("{less}{whole}{point}{part}"));
    }
    let at = i32::try_from(whole.len()).ok()?.checked_add(tens)?;
    if !(-20..=40).contains(&at) {
        return None;
    }
    let mut all = format!("{whole}{part}");
    let mut at = usize::try_from(at).unwrap_or_else(|_| {
        all.insert_str(0, &"0".repeat(at.unsigned_abs() as usize));
        0
    });
    while all.len() < at {
        all.push('0');
    }
    if at == 0 {
        all.insert(0, '0');
        at = 1;
    }
    let (whole, part) = all.split_at_checked(at)?;
    let whole = match whole.trim_start_matches('0') {
        "" => "0",
        rest => rest,
    };
    let part = part.trim_end_matches('0');
    let point = if part.is_empty() { "" } else { "." };
    Some(format!("{less}{whole}{point}{part}"))
}

/// An amount in fen; none if it has parts of a fen.
pub(crate) fn fen(text: &str) -> Option<i64> {
    let text = decimal(text)?;
    let (less, number) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text.as_str()),
    };
    let (whole, part) = number.split_once('.').unwrap_or((number, ""));
    let part = part.trim_end_matches('0');
    if part.len() > 2 {
        return None;
    }
    let all = format!("{whole}{part:0<2}").parse::<i64>().ok()?;
    Some(if less { -all } else { all })
}

/// `6%`, `0.06`, `13.00%`, `免税`.
pub(crate) fn rate(text: &str) -> Option<Rate> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    if text.contains("免税") {
        return Some(Rate::Exempt);
    }
    if text.contains("不征税") {
        return Some(Rate::Untaxed);
    }
    let other = || Some(Rate::Other(text.to_owned()));
    let (number, percent) = match text.strip_suffix(['%', '％']) {
        Some(number) => (number, true),
        None => (text, false),
    };
    let Some(number) = decimal(number) else {
        return other();
    };
    // Without a sign 0.13 is a part of one; 13, 1 and 0.5 are percent: there is no rate from 20% on.
    let part = !percent && (number.starts_with("0.0") || number.starts_with("0.1"));
    let number = if part {
        decimal(&format!("{number}E2"))
    } else {
        Some(number)
    };
    let mut number = number?;
    if number.contains('.') {
        number.truncate(number.trim_end_matches('0').trim_end_matches('.').len());
    }
    Some(Rate::Percent(number))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_read_however_they_are_written() {
        for (text, out) in [
            ("99009.9", Some(9_900_990)),
            ("¥ 1,234.50", Some(123_450)),
            ("￥-63982.10", Some(-6_398_210)),
            ("-¥12", Some(-1_200)),
            ("1.0E7", Some(1_000_000_000)),
            ("1.23456789E9", Some(123_456_789_000)),
            ("5.0E-2", Some(5)),
            (".5", Some(50)),
            ("9.90000", Some(990)),
            ("9.905", None),
            ("", None),
            ("***", None),
            ("1.2.3", None),
            ("99999999999999999999", None),
            ("1E999", None),
        ] {
            assert_eq!(fen(text), out, "{text}");
        }
        let percent = |n: &str| Some(Rate::Percent(n.to_owned()));
        for (text, out) in [
            ("0.13", percent("13")),
            ("0.015", percent("1.5")),
            ("0.010", percent("1")),
            ("0", percent("0")),
            ("1", percent("1")),
            ("0.5", percent("0.5")),
            ("0.005", percent("0.5")),
            ("13", percent("13")),
            ("13.00%", percent("13")),
            ("10%", percent("10")),
            ("0.5%", percent("0.5")),
            ("免税", Some(Rate::Exempt)),
            ("***", Some(Rate::Other("***".to_owned()))),
            ("", None),
        ] {
            assert_eq!(rate(text), out, "{text}");
        }
        for text in [
            "2024年4月2日",
            "2024-04-02 09:23:51",
            "20240402",
            "2024/4/2",
            "20240402092351",
        ] {
            assert_eq!(day(text).unwrap().to_string(), "2024-04-02", "{text}");
        }
        assert_eq!(day("24-04-02"), None);
        assert_eq!(day("20241302"), None);
    }
}
