//! Invoices issued and taken back through 百旺金穗云.

use std::fmt;

use aws_lc_rs::hmac::{HMAC_SHA256, Key, sign};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use http::{Request, Response, Uri};
use jiff::civil::{DateTime, Time};
use serde_json::{Map, Value, json};

use crate::check::{Names, invoice, yuan};
use crate::error::Error;
use crate::ids::{mobile, tax_number};
use crate::invoice::{Doubt, Invoice, Kind, Line, Party, Rate, day, decimal, part_of_one, rate};
use crate::online::{
    Answer, Call, Said, Why, check_call, find, list, request, text, unclear, visible,
};

/// What 百旺金穗云 gives a company.
#[derive(Clone, Default)]
pub struct BaiwangKeys {
    /// 网关KEY.
    pub id: String,
    /// 网关SECRET.
    pub secret: String,
    /// 企业唯一标识. Empty until [`Baiwang::company`] found it.
    pub company: String,
    /// Under which name the one who issues signs in at 电子税务局: mostly a mobile number.
    pub login: String,
    /// Where it runs, up to and with `/agentiscloud`; empty for the one in the cloud.
    pub address: String,
}

/// Invoices issued through 百旺金穗云. Make it once for each company and keep it.
pub struct Baiwang {
    keys: BaiwangKeys,
    host: String,
    path: String,
    address: String,
}

impl fmt::Debug for Baiwang {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Baiwang({})", self.host)
    }
}

/// An invoice to be issued.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Order {
    /// Your own number of it: 1 to 40 letters and digits. The same again for the same invoice, whatever happened: it is never issued twice.
    pub number: String,
    /// What it shall say. `kind` is `Special` or `Ordinary`; every line has a name, 税收分类编码, amount, rate and tax, see [`Invoice::add_up`].
    /// A line below zero is the discount of the one before it, with the same name. `drawer` is who issues it.
    pub invoice: Invoice,
    /// Whether the buyer is a natural person and no company.
    pub person: bool,
    /// Where the invoice is sent; may be empty.
    pub email: String,
    /// The mobile number it is sent to if there is no `email`; may be empty.
    pub phone: String,
    /// Why somebody who pays 3% or 1% gives up being free of tax: 1, 2 or 3 as 百旺 numbers it. 0 for everybody else.
    pub reason: u8,
    /// What some trades need besides (`tspz`, `jzfwTdys`, ...), as a JSON object in the words of 百旺. Empty if nothing.
    pub extra: String,
}

/// Why an invoice is taken back.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Because {
    /// 开票有误: something in it was wrong. Only all of it can be taken back for this.
    Mistake,
    /// 销货退回.
    Returned,
    /// 服务中止.
    Stopped,
    /// 销售折让.
    Allowance,
}

/// An invoice to be taken back: 红冲.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reversal {
    /// Your own number of it, another one than the invoice had: 1 to 40 letters and digits.
    pub number: String,
    /// The invoice as it was issued, with its number and its lines.
    pub original: Invoice,
    /// When it was issued: see [`Issued::at`].
    pub at: DateTime,
    /// Why.
    pub because: Because,
    /// What of it is taken back. Empty for all of it.
    pub parts: Vec<Part>,
    /// Who takes it back.
    pub drawer: String,
}

/// A part of a line that is taken back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Part {
    /// Which line of the original, from 0. Not a discount: it is taken back with the line before it.
    pub line: usize,
    /// How much without tax, in fen, above zero.
    pub amount: i64,
    /// How much tax, in fen.
    pub tax: i64,
}

/// How far it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Progress {
    /// It is being done: ask again in a while.
    Working,
    /// Somebody has to sign in at 电子税务局 first, on the pages of 百旺.
    Login,
    /// The one who issues has to show their face first: see [`Baiwang::face`].
    Face,
    /// The buyer or the seller has to agree within 72 hours. Only when one is taken back.
    Agreement,
    /// Here it is.
    Issued(Box<Issued>),
    /// It was cancelled, or the other side did not agree.
    Cancelled(String),
    /// It could not be done: why. Put it right and send it again under the same number.
    Failed(String),
}

/// An invoice that was issued.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Issued {
    /// The invoice. If one was taken back, it has only number, day and sums, where 百旺 says them.
    pub invoice: Invoice,
    /// When, by the clock in China: keep it, taking it back needs it.
    pub at: Option<DateTime>,
    /// Where the files are; empty as long as they are not ready.
    pub pdf: String,
    /// The same as OFD.
    pub ofd: String,
    /// The same as XML: the one that counts.
    pub xml: String,
    /// The page of the tax office where the buyer can load it.
    pub page: String,
}

const CLOUD: &str = "https://api.baiwangjs.com/swgx-saas/agentinvoiceservice-cloudservice-cloudservice/agentiscloud";
const AGENT: &str = concat!("china/", env!("CARGO_PKG_VERSION"));

/// The most lines: more are not put on one invoice.
const LINES: usize = 2000;

const NAMES: Names = Names {
    code: "fpdm",
    number: "qdfphm",
    date: "kprq",
    check: "jym",
    money: ["hjje", "hjse", "jshj"],
    note: "bz",
    seller: ["xsfMc", "xsfNsrsbh", "xsfDz", "xsfYh"],
    buyer: ["gmfMc", "gmfNsrsbh", "gmfDz", "gmfYh"],
    lines: "detailParam",
    line: [
        "spmc", "ggxh", "dw", "sl", "bhsDj", "bhsJe", "slv", "se", "spbm",
    ],
};

impl Baiwang {
    /// Reads the keys.
    pub fn new(keys: &BaiwangKeys) -> Result<Self, Error> {
        if !visible(&keys.id) || keys.id.contains('"') {
            return Err(Error::BadKey("id"));
        }
        if !visible(&keys.secret) {
            return Err(Error::BadKey("secret"));
        }
        let address = if keys.address.is_empty() {
            CLOUD
        } else {
            keys.address.trim_end_matches('/')
        };
        let uri: Uri = address.parse().map_err(|_| Error::BadKey("address"))?;
        let host = uri.authority().filter(|a| !a.as_str().contains('@'));
        let (Some(host), Some("http" | "https"), None) = (host, uri.scheme_str(), uri.query())
        else {
            return Err(Error::BadKey("address"));
        };
        Ok(Self {
            host: host.to_string(),
            path: uri.path().trim_end_matches('/').to_owned(),
            address: address.to_owned(),
            keys: keys.clone(),
        })
    }

    /// Looks up 企业唯一标识 of a company that has an account there. Once is enough: keep it in [`BaiwangKeys::company`].
    pub fn company(
        &self,
        name: &str,
        number: &str,
        call: &Call,
    ) -> Result<Request<Vec<u8>>, Error> {
        if name.is_empty() {
            return Err(Error::BadField("name"));
        }
        tax_number(number).map_err(|_| Error::BadField("number"))?;
        self.send(
            "/cloud/queryUniqueSign",
            &json!({ "nsrmc": name, "nsrsbh": number }),
            call,
        )
    }

    /// What the answer to [`Baiwang::company`] means.
    pub fn found(&self, answer: &Response<Vec<u8>>) -> Answer<String> {
        self.read(answer, |value| {
            Some(text(value, "data/qyId")).filter(|id| !id.is_empty())
        })
    }

    /// Issues an invoice. It takes a while: the answer only says that it was taken.
    pub fn issue(&self, order: &Order, call: &Call) -> Result<Request<Vec<u8>>, Error> {
        let one = &order.invoice;
        check_number(&order.number)?;
        let kind = match one.kind {
            Kind::Special => "01",
            Kind::Ordinary => "02",
            _ => return Err(Error::BadField("kind")),
        };
        check_party(&one.seller, true, "seller")?;
        check_party(&one.buyer, one.kind == Kind::Special, "buyer")?;
        if one.red || !one.replaces.is_empty() {
            return Err(Error::BadField("red"));
        }
        check_texts(one, &one.drawer)?;
        let post =
            |one: &str| visible(one) && one.split('@').filter(|p| !p.is_empty()).count() == 2;
        if !order.email.is_empty() && !order.email.split(',').all(post) {
            return Err(Error::BadField("email"));
        }
        if !order.phone.is_empty() && mobile(&order.phone).as_ref() != Ok(&order.phone) {
            return Err(Error::BadField("phone"));
        }
        if order.reason > 3 {
            return Err(Error::BadField("reason"));
        }
        if one.total.is_none_or(|t| t <= 0) {
            return Err(Error::BadField("total"));
        }
        let mut body = extra(&order.extra)?;
        let lines = lines(one)?;
        // What stands in the extra fields of a trade comes first; what the invoice says goes over it.
        body.entry("tspz").or_insert_with(|| "00".into());
        body.entry("zsfs").or_insert_with(|| "0".into());
        self.head(&mut body, one, &order.number, kind);
        put(
            &mut body,
            &[
                ("kplx", "0"),
                ("jshj", &one.total.map(yuan).unwrap_or_default()),
                ("hjje", &one.net.map(yuan).unwrap_or_default()),
                ("hjse", &one.tax.map(yuan).unwrap_or_default()),
                ("bz", &one.note),
                ("kpr", &one.drawer),
                ("sqr", &one.drawer),
                ("skr", &one.payee),
                ("fhr", &one.reviewer),
                ("gmfEmail", &order.email),
                ("gmfMobile", &order.phone),
                ("gmfzrrbs", if order.person { "Y" } else { "N" }),
            ],
        );
        if order.reason > 0 {
            put(&mut body, &[("sslkjly", &order.reason.to_string())]);
        }
        // They ask for this when a company has a very short name.
        if !order.person && one.buyer.name.chars().count() < 5 {
            put(&mut body, &[("spflxconfirm", "0")]);
        }
        body.insert("detailParam".to_owned(), lines.into());
        self.send("/cloud/v2/applyInvoice", &body.into(), call)
    }

    /// What the answer to [`Baiwang::issue`] and [`Baiwang::take_back`] means: `Done` says that it was taken, no more.
    pub fn taken(&self, answer: &Response<Vec<u8>>) -> Answer<()> {
        self.read(answer, |_| Some(()))
    }

    /// Asks how far an invoice is.
    pub fn look(&self, number: &str, call: &Call) -> Result<Request<Vec<u8>>, Error> {
        check_number(number)?;
        let body = json!({ "qyId": self.keys.company, "ddlsh": number });
        self.send("/cloud/v2/queryOrder", &body, call)
    }

    /// What the answer to [`Baiwang::look`] means.
    pub fn looked(&self, answer: &Response<Vec<u8>>) -> Answer<Progress> {
        self.read(answer, |value| {
            let data = find(value, "data/fpxx")?;
            let why = text(data, "ycyy");
            Some(match text(data, "status").as_str() {
                "0" | "1" | "9" | "10" => Progress::Working,
                // Until it is cancelled for good it counts.
                "2" | "4" | "5" | "7" | "8" => Progress::Issued(Box::new(issued(data)?)),
                "3" => Progress::Failed(why),
                "6" | "11" => Progress::Cancelled(why),
                "1003" => Progress::Face,
                "1004" => Progress::Login,
                _ => return None,
            })
        })
    }

    /// Takes an invoice back, all of it or a part. It takes a while, and the other side may have to agree: the answer only says that it was taken.
    pub fn take_back(&self, order: &Reversal, call: &Call) -> Result<Request<Vec<u8>>, Error> {
        let one = &order.original;
        check_number(&order.number)?;
        if !is_number(&one.number) || one.red {
            return Err(Error::BadField("original"));
        }
        check_texts(one, &order.drawer)?;
        if order.because == Because::Mistake && !order.parts.is_empty() {
            return Err(Error::BadField("parts"));
        }
        let kind = match one.kind {
            Kind::Special => "01",
            Kind::Ordinary => "02",
            _ => return Err(Error::BadField("kind")),
        };
        // An older one keeps its older kind: with 12 digits it was electronic, unless 04 or 05 stand at the end.
        let old = match (one.number.len(), one.code.len(), one.code.get(10..)) {
            (20, ..) => kind,
            (_, 10, _) if kind == "01" => "004",
            (_, 10, _) | (_, _, Some("04" | "05")) => "007",
            _ if kind == "01" => "028",
            _ => "026",
        };
        let because = match order.because {
            Because::Mistake => "1",
            Because::Returned => "2",
            Because::Stopped => "3",
            Because::Allowance => "4",
        };
        let (lines, net, tax) = taken_back(one, &order.parts)?;
        let mut body = Map::new();
        self.head(&mut body, one, &order.number, kind);
        put(
            &mut body,
            &[
                ("kplx", "1"),
                ("tspz", "00"),
                ("zsfs", "0"),
                ("yfpDm", &one.code),
                ("yfpHm", &one.number),
                ("yfplxdm", old),
                ("ykprq", &order.at.strftime("%Y-%m-%d %H:%M:%S").to_string()),
                ("chyydm", because),
                ("hjje", &yuan(net)),
                ("hjse", &yuan(tax)),
                ("jshj", &yuan(net.saturating_add(tax))),
                ("kpr", &order.drawer),
                ("sqr", &order.drawer),
            ],
        );
        body.insert("detailParam".to_owned(), lines.into());
        self.send("/cloud/applyElecRedInvoice", &body.into(), call)
    }

    /// Asks how far a [`Reversal`] is.
    pub fn look_back(&self, number: &str, call: &Call) -> Result<Request<Vec<u8>>, Error> {
        check_number(number)?;
        let body = json!({ "qyId": self.keys.company, "ddlsh": number, "dlzh": self.keys.login });
        self.send("/cloud/queryRedInvRes", &body, call)
    }

    /// What the answer to [`Baiwang::look_back`] means.
    pub fn looked_back(&self, answer: &Response<Vec<u8>>) -> Answer<Progress> {
        self.read(answer, |value| {
            let data = value.get("data")?;
            let why = text(data, "ycyy");
            Some(match text(data, "status").as_str() {
                "1" => Progress::Working,
                "2" => Progress::Agreement,
                "3" => Progress::Cancelled(match text(data, "hzqrxxztDm").as_str() {
                    "05" | "06" => "the other side did not agree".to_owned(),
                    "07" => "nobody agreed within 72 hours".to_owned(),
                    _ => why,
                }),
                "4" => {
                    let mut done = issued(data)?;
                    done.invoice.red = true;
                    Progress::Issued(Box::new(done))
                }
                "5" => Progress::Failed(why),
                "1003" => Progress::Face,
                "1004" => Progress::Login,
                _ => return None,
            })
        })
    }

    /// Asks for the QR code the one who issues has to scan with the app of the tax office, to show their face: when it says [`Progress::Face`].
    pub fn face(&self, number: &str, seller: &str, call: &Call) -> Result<Request<Vec<u8>>, Error> {
        check_number(number)?;
        tax_number(seller).map_err(|_| Error::BadField("seller_number"))?;
        let body = json!({
            "qyId": self.keys.company, "ddlsh": number, "nsrsbh": seller,
            "dlzh": self.keys.login, "ewmlx": "1",
        });
        self.send("/elecEwm/queryEwmrzSnyc", &body, call)
    }

    /// What the answer to [`Baiwang::face`] means: the text to show as a QR code.
    pub fn faced(&self, answer: &Response<Vec<u8>>) -> Answer<String> {
        self.read(answer, |value| {
            let fine = matches!(text(value, "data/status").as_str(), "0" | "");
            Some(text(value, "data/ewm")).filter(|code| fine && !code.is_empty())
        })
    }

    /// What everything that makes an invoice says of the two parties.
    fn head(&self, body: &mut Map<String, Value>, one: &Invoice, number: &str, kind: &str) {
        put(
            body,
            &[
                ("qyId", &self.keys.company),
                ("ddlsh", number),
                ("sksbh", &one.seller.tax_number),
                ("dlzh", &self.keys.login),
                ("fplxdm", kind),
                ("qdbz", "0"),
                ("sfwzzfp", "N"),
                ("xsfMc", &one.seller.name),
                ("xsfNsrsbh", &one.seller.tax_number),
                ("xsfDz", &one.seller.address),
                ("xsfDh", &one.seller.phone),
                ("xsfYh", &one.seller.bank),
                ("xsfZh", &one.seller.account),
                ("gmfMc", &one.buyer.name),
                ("gmfNsrsbh", &one.buyer.tax_number),
                ("gmfDz", &one.buyer.address),
                ("gmfDh", &one.buyer.phone),
                ("gmfYh", &one.buyer.bank),
                ("gmfZh", &one.buyer.account),
            ],
        );
    }

    fn send(&self, path: &str, body: &Value, call: &Call) -> Result<Request<Vec<u8>>, Error> {
        check_call(call)?;
        if path != "/cloud/queryUniqueSign" {
            if self.keys.company.is_empty() {
                return Err(Error::BadKey("company"));
            }
            if self.keys.login.is_empty() {
                return Err(Error::BadKey("login"));
            }
        }
        let date = call.now.strftime("%a, %d %b %Y %H:%M:%S GMT").to_string();
        let message = format!(
            "POST {}{path} HTTP/1.1\ndate: {date}\nhost: {}\nx-htjs-nonce: {}\nx-htjs-ua: {AGENT}",
            self.path, self.host, call.random
        );
        let key = Key::new(HMAC_SHA256, self.keys.secret.as_bytes());
        let signature = STANDARD.encode(sign(&key, message.as_bytes()));
        let who = format!(
            "hmac username=\"{}\", algorithm=\"hmac-sha256\", headers=\"request-line date host x-htjs-nonce x-htjs-ua\", signature=\"{signature}\"",
            self.keys.id
        );
        request(
            &format!("{}{path}", self.address),
            &[
                ("authorization", &who),
                ("content-type", "application/json"),
                ("date", &date),
                ("x-htjs-nonce", &call.random),
                ("x-htjs-ua", AGENT),
            ],
            STANDARD.encode(body.to_string()).into_bytes(),
        )
    }

    fn read<T>(
        &self,
        answer: &Response<Vec<u8>>,
        of: impl FnOnce(&Value) -> Option<T>,
    ) -> Answer<T> {
        let status = answer.status().as_u16();
        let value = serde_json::from_slice::<Value>(answer.body()).unwrap_or_default();
        let one_of = |a: &str, b: &str| {
            Some(text(&value, a))
                .filter(|t| !t.is_empty())
                .unwrap_or_else(|| text(&value, b))
        };
        let said = Said {
            code: text(&value, "code"),
            // `renson` is how they write it.
            text: one_of("renson", "message"),
            trace: String::new(),
        };
        match (said.code.as_str(), status) {
            ("0", 200) => of(&value).map_or_else(|| Answer::Unknown(said), Answer::Done),
            // The gate in front of it answers without a code.
            (_, 401 | 403) => Answer::Refused(Why::Rights, said),
            (_, 429) => Answer::Refused(Why::Often, said),
            ("", _) | (_, 500..) => unclear(answer),
            ("1003" | "1004", _) => Answer::Refused(Why::Rights, said),
            // It came before, so it may well be under way.
            _ if ["重复", "已存在", "已开具", "稍后", "超时", "繁忙"]
                .iter()
                .any(|w| said.text.contains(w)) =>
            {
                Answer::Unknown(said)
            }
            _ => Answer::Refused(Why::Wrong, said),
        }
    }
}

/// What to answer when 百旺 calls: `content-type: application/json`.
pub const BAIWANG_TOLD: &str = r#"{"code":"0","message":"成功"}"#;

/// Reads which order a call from 百旺 is about. Nobody signs it, so believe nothing else in it: ask with [`Baiwang::look`] or
/// [`Baiwang::look_back`]. Then answer with [`BAIWANG_TOLD`].
pub fn baiwang_told(body: &[u8]) -> Result<String, Error> {
    let clean: Vec<u8> = body
        .iter()
        .copied()
        .filter(|b| !b.is_ascii_whitespace())
        .collect();
    let bytes = STANDARD.decode(clean).map_err(|_| Error::Damaged)?;
    let value: Value = serde_json::from_slice(&bytes).map_err(|_| Error::Damaged)?;
    let number = text(&value, "ddlsh");
    check_number(&number).map_err(|_| Error::Damaged)?;
    Ok(number)
}

fn issued(data: &Value) -> Option<Issued> {
    let mut found = invoice(data, &NAMES);
    if found.number.is_empty() {
        found.number = text(data, "fphm");
    }
    if !is_number(&found.number) {
        return None;
    }
    found.kind = match text(data, "fplxdm").as_str() {
        "01" | "004" | "028" => Kind::Special,
        "02" | "007" | "025" | "026" => Kind::Ordinary,
        "03" => Kind::Vehicle,
        "04" => Kind::UsedVehicle,
        _ => Kind::Unknown,
    };
    found.replaces = [text(data, "yqdfphm"), text(data, "yfpHm")]
        .into_iter()
        .find(|n| !n.is_empty())
        .unwrap_or_default();
    found.drawer = text(data, "kpr");
    found.payee = text(data, "skr");
    found.reviewer = text(data, "fhr");
    for (party, phone, account) in [
        (&mut found.seller, "xsfDh", "xsfZh"),
        (&mut found.buyer, "gmfDh", "gmfZh"),
    ] {
        party.phone = text(data, phone);
        party.account = text(data, account);
    }
    for (line, one) in found.lines.iter_mut().zip(list(data, NAMES.lines)) {
        line.rate = match text(one, "lslbs").as_str() {
            "1" => Some(Rate::Exempt),
            "2" => Some(Rate::Untaxed),
            // Theirs is always a part of one.
            _ => decimal(&format!("{}E2", text(one, "slv"))).and_then(|r| rate(&format!("{r}%"))),
        };
    }
    Some(Issued {
        invoice: found,
        at: moment(&text(data, "kprq")),
        pdf: text(data, "pdf"),
        ofd: text(data, "ofdurl"),
        xml: text(data, "xmlurl"),
        page: text(data, "jfdz"),
    })
}

/// `20230810175324`, perhaps with thousandths, or `2022-06-06 18:31:52`.
fn moment(text: &str) -> Option<DateTime> {
    let digits: String = text.chars().filter(char::is_ascii_digit).collect();
    let part = |from, to| digits.get(from..to).and_then(|d| d.parse().ok());
    let day = day(&digits)?;
    let time = Time::new(part(8, 10)?, part(10, 12)?, part(12, 14)?, 0).ok()?;
    Some(day.to_datetime(time))
}

/// Puts what is there into the body; an empty one is left out.
fn put(body: &mut Map<String, Value>, fields: &[(&str, &str)]) {
    for (name, value) in fields {
        if !value.is_empty() {
            body.insert((*name).to_owned(), Value::from(*value));
        }
    }
}

fn extra(text: &str) -> Result<Map<String, Value>, Error> {
    if text.trim().is_empty() {
        return Ok(Map::new());
    }
    serde_json::from_str(text).map_err(|_| Error::BadField("extra"))
}

fn check_number(number: &str) -> Result<(), Error> {
    let fine = number
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'));
    if fine && (1..=40).contains(&number.len()) {
        Ok(())
    } else {
        Err(Error::BadField("number"))
    }
}

fn is_number(number: &str) -> bool {
    matches!(number.len(), 8 | 20) && number.bytes().all(|b| b.is_ascii_digit())
}

/// Nobody can print what is no letter, and somebody has to have made it.
fn check_texts(one: &Invoice, drawer: &str) -> Result<(), Error> {
    if drawer.trim().is_empty() {
        return Err(Error::BadField("drawer"));
    }
    let fine = |text: &str| !text.contains(char::is_control);
    let party = |p: &Party| {
        [
            &p.name,
            &p.tax_number,
            &p.address,
            &p.phone,
            &p.bank,
            &p.account,
        ]
        .iter()
        .all(|t| fine(t))
    };
    for (fine, which) in [
        (fine(drawer), "drawer"),
        (fine(&one.payee), "payee"),
        (fine(&one.reviewer), "reviewer"),
        (fine(&one.note.replace('\n', "")), "note"),
        (party(&one.seller), "seller"),
        (party(&one.buyer), "buyer"),
    ] {
        if !fine {
            return Err(Error::BadField(which));
        }
    }
    let bad = |l: &Line| ![&l.name, &l.spec, &l.unit].iter().all(|t| fine(t));
    match one.lines.iter().position(bad) {
        Some(line) => Err(Error::BadLine(line, "name")),
        None => Ok(()),
    }
}

/// How many, and the price of one. If only one of them is missing it is reckoned or refused: what is sent has to fit together.
fn measure(line: &Line, at: usize, amount: i64) -> Result<(String, String), Error> {
    let bad = |which| Error::BadLine(at, which);
    if line.quantity.is_empty() {
        return if line.price.is_empty() {
            Ok(Default::default())
        } else {
            Err(bad("quantity"))
        };
    }
    /// Ten places are the most they take.
    const PLACES: u32 = 10;
    let read = |text: &str| {
        let text = decimal(text)?;
        let (whole, part) = text.split_once('.').unwrap_or((&text, ""));
        let part = part.trim_end_matches('0');
        let digits = format!("{whole}{part:0<10}");
        let all = digits.parse::<i128>().ok().filter(|n| *n > 0)?;
        (part.len() <= PLACES as usize && digits.len() <= 30).then_some(all)
    };
    let write = |all: i128| {
        let one = 10_i128.pow(PLACES);
        let part = format!("{:010}", all % one);
        let part = part.trim_end_matches('0');
        let point = if part.is_empty() { "" } else { "." };
        format!("{}{point}{part}", all / one)
    };
    let quantity = read(&line.quantity).ok_or(bad("quantity"))?;
    let price = if line.price.is_empty() {
        // Fen are hundredths, and both have ten places more.
        (i128::from(amount) * 10_i128.pow(PLACES * 2 - 2) + quantity / 2) / quantity
    } else {
        read(&line.price).ok_or(bad("price"))?
    };
    if price == 0 {
        return Err(bad("price"));
    }
    Ok((write(quantity), write(price)))
}

fn check_party(party: &Party, needed: bool, which: &'static str) -> Result<(), Error> {
    if party.name.trim().is_empty() {
        return Err(Error::BadField(which));
    }
    let number = &party.tax_number;
    if (needed || !number.is_empty()) && tax_number(number).is_err() {
        return Err(Error::BadField(if which == "seller" {
            "seller_number"
        } else {
            "buyer_number"
        }));
    }
    Ok(())
}

/// The lines of a new invoice; it has to add up.
fn lines(one: &Invoice) -> Result<Vec<Value>, Error> {
    if one.lines.is_empty() || one.lines.len() > LINES {
        return Err(Error::BadField("lines"));
    }
    if one.net.is_none() || one.tax.is_none() {
        return Err(Error::BadField("net"));
    }
    if let Some(doubt) = one
        .doubts()
        .into_iter()
        .find(|d| !matches!(d, Doubt::Missing(_) | Doubt::Number))
    {
        return Err(match doubt {
            Doubt::LineTax(i) => Error::BadLine(i, "tax"),
            Doubt::LineAmount(i) => Error::BadLine(i, "price"),
            other => Error::BadField(other.code()),
        });
    }
    let mut out: Vec<Value> = Vec::new();
    let mut before: Option<&Line> = None;
    for (i, line) in one.lines.iter().enumerate() {
        let (amount, tax) = amount(line, i)?;
        let mut role = "0";
        let mut body = common(line, i, amount, tax)?;
        if amount < 0 {
            // A discount stands right after what it is for.
            let fits = before.is_some_and(|b| {
                b.name == line.name
                    && b.tax_code == line.tax_code
                    && b.rate == line.rate
                    && b.amount.is_some_and(|a| a >= -amount)
            });
            if !fits {
                return Err(Error::BadLine(i, "discount"));
            }
            if let Some(last) = out.last_mut().and_then(Value::as_object_mut) {
                last.insert("fphxz".to_owned(), "2".into());
            }
            role = "1";
            before = None;
        } else {
            let (quantity, price) = measure(line, i, amount)?;
            put(
                &mut body,
                &[
                    ("ggxh", &line.spec),
                    ("dw", &line.unit),
                    ("sl", &quantity),
                    ("dj", &price),
                ],
            );
            before = Some(line);
        }
        put(&mut body, &[("fphxz", role)]);
        out.push(body.into());
    }
    Ok(out)
}

/// An amount that can be on an invoice: more than that is a mistake, and could not be reckoned with.
fn amount(line: &Line, at: usize) -> Result<(i64, i64), Error> {
    let fine = |a: &i64| a.unsigned_abs() < 1_000_000_000_000_000;
    let amount = line.amount.filter(|a| *a != 0 && fine(a));
    let tax = Some(line.tax.unwrap_or(0)).filter(fine);
    amount.zip(tax).ok_or(Error::BadLine(at, "amount"))
}

/// What a line has in both.
fn common(line: &Line, at: usize, amount: i64, tax: i64) -> Result<Map<String, Value>, Error> {
    // `*餐饮服务*餐费`: they put the group in front themselves, by the code.
    let name = line
        .name
        .strip_prefix('*')
        .and_then(|n| n.split_once('*'))
        .map_or(line.name.as_str(), |(_, n)| n);
    if name.trim().is_empty() {
        return Err(Error::BadLine(at, "name"));
    }
    if line.tax_code.len() != 19 || !line.tax_code.bytes().all(|b| b.is_ascii_digit()) {
        return Err(Error::BadLine(at, "tax_code"));
    }
    let (part, free) = match line.rate.as_ref() {
        Some(Rate::Percent(percent)) => {
            let part = part_of_one(percent).ok_or(Error::BadLine(at, "rate"))?;
            let free = if part == "0" { "3" } else { "0" };
            (part, free)
        }
        Some(Rate::Exempt) => ("0".to_owned(), "1"),
        Some(Rate::Untaxed) => ("0".to_owned(), "2"),
        _ => return Err(Error::BadLine(at, "rate")),
    };
    let mut body = Map::new();
    put(
        &mut body,
        &[
            ("xh", &(at + 1).to_string()),
            ("hsbz", "0"),
            ("spmc", name),
            ("spbm", &line.tax_code),
            ("je", &yuan(amount)),
            ("se", &yuan(tax)),
            ("slv", &part),
            ("lslbs", free),
            ("yhzcbs", if matches!(free, "1" | "2") { "1" } else { "0" }),
            (
                "zzstsgl",
                match free {
                    "1" => "免税",
                    "2" => "不征税",
                    _ => "",
                },
            ),
        ],
    );
    Ok(body)
}

/// The lines of an invoice that takes one back, with what is taken back without tax and the tax. Below zero, all of them.
fn taken_back(one: &Invoice, parts: &[Part]) -> Result<(Vec<Value>, i64, i64), Error> {
    if one.lines.is_empty() || one.lines.len() > LINES || parts.len() > LINES {
        return Err(Error::BadField("lines"));
    }
    // A discount goes with the line before it, both under the number of the first.
    let mut whole: Vec<(usize, &Line, i64, i64, bool)> = Vec::new();
    for (i, line) in one.lines.iter().enumerate() {
        let (amount, tax) = amount(line, i)?;
        match whole.last_mut() {
            Some((_, _, sum, taxes, lowered)) if amount < 0 => {
                *sum = sum.saturating_add(amount);
                *taxes = taxes.saturating_add(tax);
                *lowered = true;
            }
            None if amount < 0 => return Err(Error::BadLine(i, "discount")),
            _ => whole.push((i, line, amount, tax, false)),
        }
    }
    let mut out = Vec::new();
    let (mut net, mut taxes) = (0_i64, 0_i64);
    let mut add =
        |i: usize, line: &Line, amount: i64, tax: i64, count: bool| -> Result<(), Error> {
            let mut body = common(line, i, -amount, -tax)?;
            put(
                &mut body,
                &[
                    ("xh", &(out.len() + 1).to_string()),
                    ("lzmxxh", &(i + 1).to_string()),
                    ("fphxz", "0"),
                    ("ggxh", &line.spec),
                    ("dw", &line.unit),
                ],
            );
            if count && !line.quantity.is_empty() {
                let (quantity, price) = measure(line, i, amount)?;
                put(
                    &mut body,
                    &[("sl", &format!("-{quantity}")), ("dj", &price)],
                );
            }
            net = net.saturating_sub(amount);
            taxes = taxes.saturating_sub(tax);
            out.push(Value::from(body));
            Ok(())
        };
    if parts.is_empty() {
        for (i, line, amount, tax, lowered) in whole {
            // Nothing is left of what was given away.
            if amount > 0 {
                add(i, line, amount, tax, !lowered)?;
            }
        }
    } else {
        let mut seen: Vec<usize> = Vec::new();
        for part in parts {
            let of = whole
                .iter()
                .find(|w| w.0 == part.line)
                .ok_or(Error::BadField("parts"))?;
            let (i, line, amount, tax, lowered) = *of;
            // Its share of the tax, give or take what rounding does.
            let share = i128::from(tax) * i128::from(part.amount) / i128::from(amount.max(1));
            let near = (i128::from(part.tax) - share).abs() <= 6
                || part.amount == amount && part.tax == tax;
            let within =
                near && (1..=amount).contains(&part.amount) && (0..=tax).contains(&part.tax);
            if !within || seen.contains(&i) {
                return Err(Error::BadField("parts"));
            }
            seen.push(i);
            add(
                i,
                line,
                part.amount,
                part.tax,
                !lowered && part.amount == amount,
            )?;
        }
    }
    if out.is_empty() {
        return Err(Error::BadField("lines"));
    }
    Ok((out, net, taxes))
}
