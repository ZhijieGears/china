//! Invoices checked by Tencent Cloud: `VatInvoiceVerifyNew`.

use std::fmt;

use http::{Request, Response};
use jiff::Timestamp;
use serde_json::{Map, Value};

use crate::check::{Checked, Checker, Names, State, air, facts, invoice, rail, whole};
use crate::error::Error;
use crate::invoice::{Invoice, Kind, day, fen, kind_of_number};
use crate::online::{
    Answer, Call, Said, Why, check_call, check_keys, find, hash, hex, mac, request, text, unclear,
};

/// What the console of Tencent Cloud shows.
#[derive(Clone, Default)]
pub struct TencentKeys {
    /// `SecretId`, of a user who may do nothing but this.
    pub id: String,
    /// `SecretKey`.
    pub secret: String,
}

/// Invoices checked by Tencent Cloud. Make it once and keep it.
pub struct Tencent {
    keys: TencentKeys,
}

impl fmt::Debug for Tencent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Tencent")
    }
}

const HOST: &str = "ocr.tencentcloudapi.com";

impl Tencent {
    /// Reads the keys.
    pub fn new(keys: &TencentKeys) -> Result<Self, Error> {
        check_keys(&keys.id, &keys.secret)?;
        Ok(Self { keys: keys.clone() })
    }
}

const NAMES: Names = Names {
    code: "Code",
    number: "Number",
    date: "Date",
    check: "CheckCode",
    money: ["AmountWithoutTax", "TaxAmount", "AmountWithTax"],
    note: "Remark",
    seller: [
        "SellerName",
        "SellerTaxCode",
        "SellerAddressPhone",
        "SellerBankAccount",
    ],
    buyer: [
        "BuyerName",
        "BuyerTaxCode",
        "BuyerAddressPhone",
        "BuyerBankAccount",
    ],
    lines: "Items",
    line: [
        "Name",
        "Spec",
        "Unit",
        "Quantity",
        "UnitPrice",
        "AmountWithoutTax",
        "TaxRate",
        "TaxAmount",
        "TaxClassifyCode",
    ],
};

/// The kinds as Tencent numbers them.
fn kind(found: &Invoice, number: &str) -> Kind {
    match number {
        "01" | "08" | "0901" | "0920" => Kind::Special,
        "04" | "10" | "11" | "0904" | "0910" => Kind::Ordinary,
        "14" | "8208" => Kind::Toll,
        "03" | "0903" | "0930" => Kind::Vehicle,
        "15" | "0915" | "0940" => Kind::UsedVehicle,
        "83" => Kind::Rail,
        "61" => Kind::Air,
        _ => kind_of_number(&found.code),
    }
}

fn refused(code: &str) -> Option<Why> {
    Some(match code {
        "ResourceNotFound.NoInvoice" => Why::NotFound,
        "FailedOperation.InvoiceMismatch" => Why::Differs,
        "ResourceNotFound.NotSupportCurrentInvoiceQuery" => Why::TooNew,
        "FailedOperation.CountLimitError" => Why::Often,
        "FailedOperation.ArrearsError"
        | "ResourceUnavailable.InArrears"
        | "ResourceUnavailable.ResourcePackageRunOut"
        | "ResourcesSoldOut.ChargeStatusException" => Why::Funds,
        "FailedOperation.UnOpenError" => Why::Rights,
        _ => match code.split('.').next().unwrap_or_default() {
            "AuthFailure" | "UnauthorizedOperation" => Why::Rights,
            "RequestLimitExceeded" | "LimitExceeded" => Why::Often,
            "InvalidParameter"
            | "InvalidParameterValue"
            | "MissingParameter"
            | "UnknownParameter"
            | "UnsupportedOperation"
            | "ResourceNotFound" => Why::Wrong,
            // The network of the tax office, an error nobody knows.
            _ => return None,
        },
    })
}

impl Checker for Tencent {
    fn check(&self, invoice: &Invoice, call: &Call) -> Result<Request<Vec<u8>>, Error> {
        check_call(call)?;
        let facts = facts(invoice)?;
        let mut body = Map::new();
        for (name, value) in [
            ("InvoiceCode", facts.code),
            ("InvoiceNo", facts.number),
            ("InvoiceDate", &facts.date.to_string()),
            ("Amount", &facts.amount),
            ("CheckCode", facts.last),
        ] {
            if !value.is_empty() {
                body.insert(name.to_owned(), Value::from(value));
            }
        }
        let body = Value::Object(body).to_string();
        let who = authorize(&self.keys, &body, call.now);
        request(
            &format!("https://{HOST}/"),
            &[
                ("authorization", &who),
                ("content-type", "application/json; charset=utf-8"),
                ("x-tc-action", "VatInvoiceVerifyNew"),
                ("x-tc-version", "2018-11-19"),
                ("x-tc-timestamp", &call.now.as_second().to_string()),
            ],
            body.into_bytes(),
        )
    }

    fn checked(&self, answer: &Response<Vec<u8>>) -> Answer<Checked> {
        let value = serde_json::from_slice::<Value>(answer.body()).ok();
        let Some(value) = value.as_ref().and_then(|v| v.get("Response")) else {
            return unclear(answer);
        };
        let trace = text(value, "RequestId");
        if let Some(error) = value.get("Error") {
            let said = Said {
                code: text(error, "Code"),
                text: text(error, "Message"),
                trace,
            };
            return match refused(&said.code) {
                Some(why) => Answer::Refused(why, said),
                None => Answer::Unknown(said),
            };
        }
        let train = find(value, "ElectronicTrainTicket").filter(|t| !text(t, "Number").is_empty());
        let flight =
            find(value, "ElectronicAirTransport").filter(|t| !text(t, "Number").is_empty());
        let said = |code: &str| Said {
            code: code.to_owned(),
            text: String::new(),
            trace: trace.clone(),
        };
        // Tickets have a place of their own, with a state of their own.
        let (found, mark) = if let Some(ticket) = train.or(flight) {
            let mut found = Invoice {
                kind: if train.is_some() {
                    Kind::Rail
                } else {
                    Kind::Air
                },
                number: text(ticket, "Number"),
                date: day(&text(ticket, "Date")),
                net: fen(&text(ticket, "Amount")),
                tax: fen(&text(ticket, "Tax")),
                total: fen(&text(ticket, "Total")),
                trip: Some(if train.is_some() {
                    rail(ticket)
                } else {
                    air(ticket)
                }),
                ..Invoice::default()
            };
            found.buyer.name = text(ticket, "BuyerName");
            found.buyer.tax_number = text(ticket, "BuyerTaxCode");
            let mark = match text(ticket, "StateCode").as_str() {
                "0" => "N",
                "2" => "Y",
                "3" => "H",
                _ => "",
            };
            (found, mark.to_owned())
        } else if let Some(data) = value.get("Invoice").filter(|v| v.is_object()) {
            let mut found = invoice(data, &NAMES);
            found.kind = kind(&found, &text(data, "Type"));
            found.words = text(data, "AmountWithTaxCN");
            found.drawer = text(data, "IssuerName");
            found.payee = text(data, "PayeeName");
            found.reviewer = text(data, "ReviewerName");
            found.red |= data.get("RedLetterInvoiceMark") == Some(&Value::Bool(true));
            (found, text(data, "IsAbandoned"))
        } else {
            return Answer::Unknown(said("no_invoice"));
        };
        let state = match mark.as_str() {
            "N" => State::Valid,
            "Y" => State::Cancelled,
            "H" | "HF" => State::Reversed,
            "HP" => State::PartlyReversed,
            // It may not count any more: nobody is told that it does.
            _ => return Answer::Unknown(said("no_state")),
        };
        if !whole(&found) || answer.status() != 200 {
            return Answer::Unknown(said("no_invoice"));
        }
        Answer::Done(Checked {
            invoice: found,
            state,
        })
    }
}

/// `TC3-HMAC-SHA256`.
fn authorize(keys: &TencentKeys, body: &str, now: Timestamp) -> String {
    let whole = format!(
        "POST\n/\n\ncontent-type:application/json; charset=utf-8\nhost:{HOST}\n\ncontent-type;host\n{}",
        hash(body.as_bytes())
    );
    let day = now.strftime("%Y-%m-%d").to_string();
    let scope = format!("{day}/ocr/tc3_request");
    let message = format!(
        "TC3-HMAC-SHA256\n{}\n{scope}\n{}",
        now.as_second(),
        hash(whole.as_bytes())
    );
    let mut key = mac(format!("TC3{}", keys.secret).as_bytes(), &day);
    for part in ["ocr", "tc3_request", message.as_str()] {
        key = mac(&key, part);
    }
    format!(
        "TC3-HMAC-SHA256 Credential={}/{scope}, SignedHeaders=content-type;host, Signature={}",
        keys.id,
        hex(&key)
    )
}
