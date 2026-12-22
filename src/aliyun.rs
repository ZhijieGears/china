//! Invoices checked by Alibaba Cloud: `VerifyVATInvoice`.

use std::fmt;

use http::{Request, Response};
use serde_json::Value;

use crate::check::{Checked, Checker, Names, State, facts, invoice, no_tax};
use crate::error::Error;
use crate::invoice::{Invoice, kind_of_code};
use crate::online::{
    Answer, Call, Said, Why, check_call, check_keys, hash, hex, mac, plain, request, text, unclear,
};

/// What the console of Alibaba Cloud shows.
#[derive(Clone, Default)]
pub struct AliyunKeys {
    /// `AccessKey ID`, of a user who may do nothing but this.
    pub id: String,
    /// `AccessKey Secret`.
    pub secret: String,
}

/// Invoices checked by Alibaba Cloud. Make it once and keep it.
pub struct Aliyun {
    keys: AliyunKeys,
}

impl fmt::Debug for Aliyun {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Aliyun")
    }
}

const HOST: &str = "ocr-api.cn-hangzhou.aliyuncs.com";

impl Aliyun {
    /// Reads the keys.
    pub fn new(keys: &AliyunKeys) -> Result<Self, Error> {
        check_keys(&keys.id, &keys.secret)?;
        Ok(Self { keys: keys.clone() })
    }
}

const NAMES: Names = Names {
    code: "invoiceCode",
    number: "invoiceNumber",
    date: "invoiceDate",
    check: "checkCode",
    money: ["invoiceMoney", "allTax", "allValoremTax"],
    note: "note",
    seller: [
        "salerName",
        "salerTaxpayerNumber",
        "salerAddressOrPhone",
        "salerBankAndNumber",
    ],
    buyer: [
        "purchaserName",
        "purchaserTaxpayerNumber",
        "purchaserAddressOrPhone",
        "purchaserBankAndNumber",
    ],
    lines: "detailList",
    line: [
        "goodsName",
        "standard",
        "unit",
        "num",
        "netValue",
        "detailAmount",
        "taxRate",
        "allTax",
        "taxClassifyCode",
    ],
};

fn refused(code: &str) -> Option<Why> {
    Some(match code {
        "009" => Why::NotFound,
        "006" => Why::Differs,
        "10014" => Why::TooNew,
        "10017" => Why::TooOld,
        "002" | "104" | "131003" | "131005" | "152000" | "121001" => Why::Often,
        "115" | "131004" => Why::Funds,
        "10020" | "131002" => Why::Rights,
        "005" | "105" | "108" | "109" | "110" | "111" | "112" | "113" | "114" | "1005" | "1010"
        | "1011" | "10015" | "10016" | "10018" | "111000" | "111001" => Why::Wrong,
        // The tax office does not answer, or nobody says why there is nothing.
        _ => return None,
    })
}

impl Checker for Aliyun {
    fn check(&self, invoice: &Invoice, call: &Call) -> Result<Request<Vec<u8>>, Error> {
        check_call(call)?;
        let facts = facts(invoice)?;
        let date = facts.date.strftime("%Y%m%d").to_string();
        // In the order of their names; nothing in them has to be escaped.
        let query: Vec<String> = [
            ("InvoiceCode", facts.code),
            ("InvoiceDate", date.as_str()),
            ("InvoiceNo", facts.number),
            ("InvoiceSum", facts.amount.as_str()),
            ("VerifyCode", facts.last),
        ]
        .iter()
        .filter(|(_, value)| !value.is_empty())
        .map(|(name, value)| format!("{name}={value}"))
        .collect();
        if !plain(facts.last) {
            return Err(Error::BadField("check_code"));
        }
        let query = query.join("&");
        let empty = hash(b"");
        let now = call.now.strftime("%Y-%m-%dT%H:%M:%SZ").to_string();
        let headers = [
            ("host", HOST),
            ("x-acs-action", "VerifyVATInvoice"),
            ("x-acs-content-sha256", empty.as_str()),
            ("x-acs-date", now.as_str()),
            ("x-acs-signature-nonce", call.random.as_str()),
            ("x-acs-version", "2021-07-07"),
        ];
        let who = authorize(&self.keys, &query, &headers, &empty);
        let mut all = vec![("authorization", who.as_str())];
        // The host is in the address.
        all.extend_from_slice(headers.get(1..).unwrap_or(&[]));
        request(&format!("https://{HOST}/?{query}"), &all, Vec::new())
    }

    fn checked(&self, answer: &Response<Vec<u8>>) -> Answer<Checked> {
        let Ok(value) = serde_json::from_slice::<Value>(answer.body()) else {
            return unclear(answer);
        };
        let trace = text(&value, "RequestId");
        let code = text(&value, "Code");
        if !code.is_empty() && code != "200" {
            let said = Said {
                text: text(&value, "Message"),
                trace,
                code,
            };
            let why = match said.code.as_str() {
                c if c.starts_with("Throttling") => Why::Often,
                c if c.contains("Arrears") || c.contains("Overdue") || c.contains("NotEnough") => {
                    Why::Funds
                }
                c if [
                    "InvalidAccessKeyId",
                    "Forbidden",
                    "NoPermission",
                    "SignatureDoesNotMatch",
                    "InvalidTimeStamp",
                    "ocrServiceNotOpen",
                ]
                .iter()
                .any(|start| c.starts_with(start)) =>
                {
                    Why::Rights
                }
                _ if answer.status().is_client_error() => Why::Wrong,
                _ => return Answer::Unknown(said),
            };
            return Answer::Refused(why, said);
        }
        // The data is JSON in a text.
        let inside = text(&value, "Data");
        let Ok(inside) = serde_json::from_str::<Value>(&inside) else {
            return unclear(answer);
        };
        let said = Said {
            code: text(&inside, "code"),
            text: text(&inside, "msg"),
            trace,
        };
        if !matches!(said.code.as_str(), "001" | "000000") {
            return match refused(&said.code) {
                Some(why) => Answer::Refused(why, said),
                None => Answer::Unknown(said),
            };
        }
        let Some(data) = inside.get("data") else {
            return Answer::Unknown(said);
        };
        let mut found = invoice(data, &NAMES);
        found.kind = kind_of_code(&text(data, "invoiceType"));
        found.replaces = text(data, "blueInvoiceNo");
        no_tax(&mut found, &text(data, "zeroTaxRateFlag"));
        let state = match text(data, "invalidMark").as_str() {
            "N" => State::Valid,
            "Y" => State::Cancelled,
            "H" | "8" => State::Reversed,
            "7" => State::PartlyReversed,
            // It may not count any more: nobody is told that it does.
            _ => return Answer::Unknown(said),
        };
        if found.number.is_empty() {
            return Answer::Unknown(said);
        }
        Answer::Done(Checked {
            invoice: found,
            state,
        })
    }
}

/// `ACS3-HMAC-SHA256`; the headers in the order of their names.
fn authorize(keys: &AliyunKeys, query: &str, headers: &[(&str, &str)], body: &str) -> String {
    let lines: String = headers.iter().map(|(n, v)| format!("{n}:{v}\n")).collect();
    let names: Vec<&str> = headers.iter().map(|h| h.0).collect();
    let names = names.join(";");
    let whole = format!("POST\n/\n{query}\n{lines}\n{names}\n{body}");
    let message = format!("ACS3-HMAC-SHA256\n{}", hash(whole.as_bytes()));
    let signature = hex(&mac(keys.secret.as_bytes(), &message));
    let id = &keys.id;
    format!("ACS3-HMAC-SHA256 Credential={id},SignedHeaders={names},Signature={signature}")
}
