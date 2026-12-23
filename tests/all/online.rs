use aws_lc_rs::hmac::{HMAC_SHA256, Key, sign};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use china::{
    Aliyun, AliyunKeys, Answer, BAIWANG_TOLD, Baiwang, BaiwangKeys, Because, Call, Checked,
    Checker, Error, Invoice, Kind, Line, Order, Part, Party, Progress, Rate, Reversal, State,
    Tencent, TencentKeys, Why, baiwang_told, invoice_from_code,
};
use http::{Request, Response};
use jiff::civil::{date, datetime};
use serde_json::{Value, json};

/// Made up; their check digits are right.
const BUYER: &str = "911101080000000194";
const SELLER: &str = "91310115000000027G";

fn call() -> Call {
    Call {
        now: "2025-03-06T01:02:03Z".parse().expect("a time"),
        random: "abcdefghijklmnop".to_owned(),
    }
}

fn answer(status: u16, body: &Value) -> Response<Vec<u8>> {
    let mut out = Response::new(body.to_string().into_bytes());
    *out.status_mut() = status.try_into().expect("a status");
    out
}

fn header<'a>(request: &'a Request<Vec<u8>>, name: &str) -> &'a str {
    request
        .headers()
        .get(name)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
}

fn aliyun() -> Aliyun {
    Aliyun::new(&AliyunKeys {
        id: "keyid".into(),
        secret: "keysecret".into(),
    })
    .expect("keys")
}

fn tencent() -> Tencent {
    Tencent::new(&TencentKeys {
        id: "keyid".into(),
        secret: "keysecret".into(),
    })
    .expect("keys")
}

fn new() -> Invoice {
    invoice_from_code("01,32,,25117000000000000017,113.5,20250305,,A1B2").expect("a code")
}

fn old() -> Invoice {
    invoice_from_code("01,04,011002500111,00000001,100.00,20200102,00000000000000123456,A1B2,")
        .expect("a code")
}

#[test]
fn asks_alibaba() -> Result<(), Error> {
    let request = aliyun().check(&old(), &call())?;
    assert_eq!(
        request.uri(),
        "https://ocr-api.cn-hangzhou.aliyuncs.com/?InvoiceCode=011002500111&InvoiceDate=20200102&InvoiceNo=00000001&InvoiceSum=100.00&VerifyCode=123456"
    );
    // Reckoned by another program.
    assert_eq!(
        header(&request, "authorization"),
        "ACS3-HMAC-SHA256 Credential=keyid,SignedHeaders=host;x-acs-action;x-acs-content-sha256;x-acs-date;x-acs-signature-nonce;x-acs-version,Signature=b24f247ed93a41cba2f3fa33883ead22437f976b0a1b6516529895065507a572"
    );
    assert!(!format!("{request:?}").contains("Signature="));
    let request = aliyun().check(&new(), &call())?;
    assert_eq!(
        request.uri().query(),
        Some("InvoiceDate=20250305&InvoiceNo=25117000000000000017&InvoiceSum=113.50")
    );
    Ok(())
}

#[test]
fn asks_tencent() -> Result<(), Error> {
    let request = tencent().check(&old(), &call())?;
    let body: Value = serde_json::from_slice(request.body()).map_err(|_| Error::Damaged)?;
    assert_eq!(
        body,
        json!({ "InvoiceCode": "011002500111", "InvoiceNo": "00000001", "InvoiceDate": "2020-01-02", "Amount": "100.00", "CheckCode": "123456" })
    );
    assert_eq!(header(&request, "x-tc-timestamp"), "1741222923");
    // Reckoned by another program, for both orders of the fields: `preserve_order` of `serde_json` changes it.
    let signature = if request.body().starts_with(br#"{"Amount"#) {
        "56d59998f32b64a5f35c15cdd03fd48af67e3ef61049f3ef2598a55262b4bbf5"
    } else {
        "58c037ab9d114c9511e8d1e6c3fbd1fc7a1b9ca495b3c3edaab01c9ce361a794"
    };
    assert_eq!(
        header(&request, "authorization"),
        format!(
            "TC3-HMAC-SHA256 Credential=keyid/2025-03-06/ocr/tc3_request, SignedHeaders=content-type;host, Signature={signature}"
        )
    );
    Ok(())
}

#[test]
fn does_not_ask_without_what_is_needed() {
    let ask = |change: fn(&mut Invoice)| {
        let mut one = old();
        change(&mut one);
        aliyun().check(&one, &call()).map(|_| ())
    };
    assert_eq!(ask(|i| i.net = None), Ok(()));
    assert_eq!(
        ask(|i| (i.net, i.check_code) = (None, String::new())),
        Err(Error::BadField("check_code"))
    );
    assert_eq!(
        ask(|i| i.number = "1".into()),
        Err(Error::BadField("number"))
    );
    assert_eq!(
        ask(|i| i.number = "0000000&".into()),
        Err(Error::BadField("number"))
    );
    assert_eq!(ask(|i| i.code.clear()), Err(Error::BadField("code")));
    assert_eq!(ask(|i| i.date = None), Err(Error::BadField("date")));
    assert_eq!(
        ask(|i| i.check_code = "密码密码".into()),
        Err(Error::BadField("check_code"))
    );
    let mut one = new();
    one.total = None;
    assert_eq!(
        tencent().check(&one, &call()).map(|_| ()),
        Err(Error::BadField("total"))
    );
    let short = Call {
        random: "abc".into(),
        ..call()
    };
    assert_eq!(
        tencent().check(&new(), &short).map(|_| ()),
        Err(Error::BadField("random"))
    );
    let keys = AliyunKeys {
        id: "a b".into(),
        secret: "x".into(),
    };
    assert_eq!(Aliyun::new(&keys).map(|_| ()), Err(Error::BadKey("id")));
    assert_eq!(
        Tencent::new(&TencentKeys {
            id: "a".into(),
            secret: String::new()
        })
        .map(|_| ()),
        Err(Error::BadKey("secret"))
    );
}

fn ali(inside: &Value) -> Answer<Checked> {
    aliyun().checked(&answer(
        200,
        &json!({ "RequestId": "r1", "Data": inside.to_string() }),
    ))
}

#[test]
fn understands_alibaba() {
    let data = json!({ "code": "001", "msg": "成功", "data": {
        "invoiceType": "10", "invoiceCode": "011002500111", "invoiceNumber": "00000001", "invoiceDate": "20200102",
        "invoiceMoney": "100.00", "allTax": "3.00", "allValoremTax": "103.00", "checkCode": "00000000000000123456",
        "salerName": "示例餐饮有限公司", "salerTaxpayerNumber": SELLER, "purchaserName": "示例科技(北京)有限公司", "invalidMark": "N",
        "detailList": [{ "goodsName": "*餐饮服务*餐费", "num": "1", "netValue": "100", "detailAmount": "100.00", "taxRate": "3", "allTax": "3.00", "unit": "次" }] } });
    let Answer::Done(checked) = ali(&data) else {
        panic!("not done")
    };
    assert_eq!(checked.state, State::Valid);
    let mut ours = checked.invoice;
    assert_eq!(
        (ours.kind, ours.total, ours.date),
        (Kind::Ordinary, Some(10_300), Some(date(2020, 1, 2)))
    );
    assert_eq!(
        ours.lines.first().and_then(|l| l.rate.clone()),
        Some(Rate::Percent("3".into()))
    );
    assert_eq!(ours.doubts(), []);

    // What somebody handed in, against it.
    let theirs = ours.clone();
    ours.buyer.name = "示例科技（北京） 有限公司".into();
    ours.seller.tax_number = "9131****00000027G".into();
    assert_eq!(theirs.differs(&ours), ["seller_number"]);
    ours.seller.tax_number = "91310*******00027g".into();
    ours.net = None;
    assert_eq!(theirs.differs(&ours), Vec::<&str>::new());
    ours.total = Some(1);
    ours.date = Some(date(2020, 1, 3));
    assert_eq!(theirs.differs(&ours), ["total", "date"]);

    for (mark, state) in [
        ("Y", State::Cancelled),
        ("H", State::Reversed),
        ("8", State::Reversed),
        ("7", State::PartlyReversed),
    ] {
        let mut data = data.clone();
        *data.pointer_mut("/data/invalidMark").expect("there") = mark.into();
        assert!(
            matches!(ali(&data), Answer::Done(c) if c.state == state),
            "{mark}"
        );
    }
    let mut odd = data.clone();
    *odd.pointer_mut("/data/invalidMark").expect("there") = "?".into();
    assert!(matches!(ali(&odd), Answer::Unknown(_)));

    for (code, why) in [
        ("009", Why::NotFound),
        ("006", Why::Differs),
        ("10014", Why::TooNew),
        ("10017", Why::TooOld),
        ("002", Why::Often),
        ("114", Why::Wrong),
        ("131002", Why::Rights),
        ("115", Why::Funds),
    ] {
        assert!(
            matches!(ali(&json!({ "code": code, "msg": "x" })), Answer::Refused(w, said) if w == why && said.code == code && said.trace == "r1"),
            "{code}"
        );
    }
    for code in ["1021", "106", "000001", "999"] {
        assert!(
            matches!(ali(&json!({ "code": code })), Answer::Unknown(_)),
            "{code}"
        );
    }
    let says = |status: u16, code: &str| {
        aliyun().checked(&answer(status, &json!({ "Code": code, "Message": "m" })))
    };
    assert!(matches!(
        says(403, "InvalidAccessKeyId.NotFound"),
        Answer::Refused(Why::Rights, _)
    ));
    assert!(matches!(
        says(400, "Throttling.User"),
        Answer::Refused(Why::Often, _)
    ));
    assert!(matches!(
        says(400, "MissingInvoiceNo"),
        Answer::Refused(Why::Wrong, _)
    ));
    assert!(matches!(
        says(503, "ServiceUnavailable"),
        Answer::Unknown(_)
    ));
    assert!(
        matches!(aliyun().checked(&Response::new(b"<html>".to_vec())), Answer::Unknown(said) if said.code == "damaged")
    );
}

#[test]
fn understands_tencent() {
    let of = |inside: Value| tencent().checked(&answer(200, &json!({ "Response": inside })));
    let Answer::Done(one) = of(json!({ "RequestId": "r", "Invoice": {
        "Code": "", "Number": "25117000000000000017", "Date": "20250305", "Type": "0920", "IsAbandoned": "HP",
        "AmountWithoutTax": "100.00", "TaxAmount": "13.00", "AmountWithTax": "113.00", "AmountWithTaxCN": "壹佰壹拾叁圆整",
        "SellerName": "示例有限公司", "BuyerName": "示例科技有限公司", "BuyerTaxCode": BUYER,
        "Items": [{ "Name": "*软件*维护", "Quantity": "1", "UnitPrice": "100", "AmountWithoutTax": "100.00", "TaxRate": "13%", "TaxAmount": "13.00" }] },
        "ElectronicTrainTicket": null, "PassInvoiceInfoList": null }))
    else {
        panic!("not done")
    };
    assert_eq!(
        (one.state, one.invoice.kind, one.invoice.total),
        (State::PartlyReversed, Kind::Special, Some(11_300))
    );
    assert_eq!(one.invoice.doubts(), []);

    let Answer::Done(rail) = of(
        json!({ "RequestId": "r", "Invoice": null, "ElectronicTrainTicket": {
        "Number": "25119110010000000001", "Date": "2025-01-08", "Total": "662.00", "Tax": "54.66", "Amount": "607.34", "StateCode": "0",
        "PassengerName": "李四", "TrainNumber": "G1", "StationGetOn": "北京南", "StationGetOff": "上海虹桥", "DateGetOn": "2025-01-06", "TimeGetOn": "09:00" } }),
    ) else {
        panic!("not done")
    };
    assert_eq!((rail.state, rail.invoice.kind), (State::Valid, Kind::Rail));
    assert_eq!(
        rail.invoice
            .trip
            .and_then(|t| t.legs.first().map(|l| l.number.clone())),
        Some("G1".to_owned())
    );

    let Answer::Done(air) = of(
        json!({ "Invoice": null, "ElectronicAirTransport": { "Number": "25997000000000000001", "Date": "2025-02-01", "Total": "1183.60", "StateCode": "3", "Fare": "1000",
        "ElectronicAirTransportDetails": [{ "StationGetOn": "北京", "StationGetOff": "厦门", "FlightNumber": "XX0001" }] } }),
    ) else {
        panic!("not done")
    };
    assert_eq!(
        (air.state, air.invoice.kind, air.invoice.total),
        (State::Reversed, Kind::Air, Some(118_360))
    );

    for (code, why) in [
        ("ResourceNotFound.NoInvoice", Why::NotFound),
        ("FailedOperation.InvoiceMismatch", Why::Differs),
        ("FailedOperation.CountLimitError", Why::Often),
        ("RequestLimitExceeded", Why::Often),
        ("ResourceUnavailable.InArrears", Why::Funds),
        ("AuthFailure.SignatureFailure", Why::Rights),
        ("InvalidParameterValue.PriceOrVerification", Why::Wrong),
    ] {
        let answer = of(json!({ "RequestId": "r", "Error": { "Code": code, "Message": "m" } }));
        assert!(
            matches!(answer, Answer::Refused(w, _) if w == why),
            "{code}"
        );
    }
    assert!(matches!(
        of(json!({ "Error": { "Code": "ResourceUnavailable.TaxNetworkError" } })),
        Answer::Unknown(_)
    ));
    assert!(matches!(
        of(json!({ "Error": { "Code": "InternalError" } })),
        Answer::Unknown(_)
    ));
    assert!(matches!(
        of(json!({ "RequestId": "r" })),
        Answer::Unknown(_)
    ));
    // An answer with nothing to compare, or one that came with a failure, is none.
    assert!(matches!(
        of(json!({ "Invoice": { "Number": "25117000000000000017", "IsAbandoned": "N" } })),
        Answer::Unknown(_)
    ));
    let fine = json!({ "Response": { "Invoice": { "Number": "25117000000000000017", "Date": "20250305", "AmountWithTax": "1", "IsAbandoned": "N" } } });
    assert!(matches!(
        tencent().checked(&answer(200, &fine)),
        Answer::Done(_)
    ));
    assert!(matches!(
        tencent().checked(&answer(502, &fine)),
        Answer::Unknown(_)
    ));
    // Nobody is told that one counts of which nothing is said.
    assert!(matches!(
        of(json!({ "Invoice": { "Number": "1" } })),
        Answer::Unknown(_)
    ));
    assert!(matches!(
        tencent().checked(&answer(502, &json!("x"))),
        Answer::Unknown(_)
    ));
}

fn baiwang() -> Baiwang {
    Baiwang::new(&BaiwangKeys {
        id: "key".into(),
        secret: "keysecret".into(),
        company: "1600000000000000002".into(),
        login: "13800138000".into(),
        address: String::new(),
    })
    .expect("keys")
}

fn sold() -> Invoice {
    let line = |name: &str, amount, rate: Rate| Line {
        name: name.into(),
        amount: Some(amount),
        rate: Some(rate),
        tax_code: "1090511010000000000".into(),
        ..Line::default()
    };
    let mut first = line("*电子计算机*笔记本", 1_000_000, Rate::Percent("13".into()));
    (first.quantity, first.price, first.unit) = ("2".into(), "5000".into(), "台".into());
    let mut out = Invoice {
        kind: Kind::Special,
        seller: Party {
            name: "示例商贸有限公司".into(),
            tax_number: SELLER.into(),
            ..Party::default()
        },
        buyer: Party {
            name: "示例科技有限公司".into(),
            tax_number: BUYER.into(),
            ..Party::default()
        },
        lines: vec![
            first,
            line("*电子计算机*笔记本", -40_000, Rate::Percent("13".into())),
            line("教材", 5_000, Rate::Exempt),
        ],
        drawer: "张三".into(),
        ..Invoice::default()
    };
    out.add_up().expect("it adds up");
    out
}

fn body(request: &Request<Vec<u8>>) -> Value {
    let text = STANDARD.decode(request.body()).expect("Base64");
    serde_json::from_slice(&text).expect("JSON")
}

#[test]
fn issues_an_invoice() -> Result<(), Error> {
    let order = Order {
        number: "A-1".into(),
        invoice: sold(),
        email: "a@example.com".into(),
        extra: r#"{"tspz":"01"}"#.into(),
        ..Order::default()
    };
    let request = baiwang().issue(&order, &call())?;
    assert_eq!(
        request.uri(),
        "https://api.baiwangjs.com/swgx-saas/agentinvoiceservice-cloudservice-cloudservice/agentiscloud/cloud/v2/applyInvoice"
    );
    assert_eq!(header(&request, "date"), "Thu, 06 Mar 2025 01:02:03 GMT");
    // The version of this library is signed, too.
    let signed = concat!(
        "POST /swgx-saas/agentinvoiceservice-cloudservice-cloudservice/agentiscloud/cloud/v2/applyInvoice HTTP/1.1\n",
        "date: Thu, 06 Mar 2025 01:02:03 GMT\n",
        "host: api.baiwangjs.com\n",
        "x-htjs-nonce: abcdefghijklmnop\n",
        "x-htjs-ua: china/",
        env!("CARGO_PKG_VERSION")
    );
    let signature = STANDARD.encode(sign(
        &Key::new(HMAC_SHA256, b"keysecret"),
        signed.as_bytes(),
    ));
    assert_eq!(
        header(&request, "authorization"),
        format!(
            r#"hmac username="key", algorithm="hmac-sha256", headers="request-line date host x-htjs-nonce x-htjs-ua", signature="{signature}""#
        )
    );
    let sent = body(&request);
    let is = |path: &str, what: &str| {
        assert_eq!(
            sent.pointer(path).and_then(Value::as_str),
            Some(what),
            "{path}"
        )
    };
    is("/ddlsh", "A-1");
    is("/qyId", "1600000000000000002");
    is("/fplxdm", "01");
    is("/kplx", "0");
    is("/tspz", "01");
    is("/hjje", "9650.00");
    is("/hjse", "1248.00");
    is("/jshj", "10898.00");
    is("/detailParam/0/spmc", "笔记本");
    is("/detailParam/0/fphxz", "2");
    is("/detailParam/0/slv", "0.13");
    is("/detailParam/0/dj", "5000");
    is("/detailParam/1/fphxz", "1");
    is("/detailParam/1/je", "-400.00");
    is("/detailParam/1/se", "-52.00");
    is("/detailParam/2/fphxz", "0");
    is("/detailParam/2/lslbs", "1");
    is("/detailParam/2/slv", "0");
    is("/detailParam/2/zzstsgl", "免税");
    assert_eq!(sent.pointer("/detailParam/1/sl"), None);

    let refused = |change: fn(&mut Order)| {
        let mut one = order.clone();
        change(&mut one);
        baiwang().issue(&one, &call()).err()
    };
    let field = |name| Some(Error::BadField(name));
    let line = |at, name| Some(Error::BadLine(at, name));
    assert_eq!(refused(|o| o.number = String::new()), field("number"));
    assert_eq!(refused(|o| o.number = "x".repeat(41)), field("number"));
    assert_eq!(refused(|o| o.invoice.kind = Kind::Rail), field("kind"));
    assert_eq!(
        refused(|o| o.invoice.buyer.tax_number.clear()),
        field("buyer_number")
    );
    assert_eq!(
        refused(|o| (o.invoice.buyer.tax_number, o.invoice.kind) = (String::new(), Kind::Ordinary)),
        None
    );
    assert_eq!(refused(|o| o.invoice.seller.name.clear()), field("seller"));
    assert_eq!(refused(|o| o.invoice.drawer.clear()), field("drawer"));
    assert_eq!(refused(|o| o.invoice.net = Some(1)), field("net"));
    assert_eq!(refused(|o| o.invoice.total = Some(-1)), field("total"));
    assert_eq!(refused(|o| o.invoice.lines.clear()), field("lines"));
    assert_eq!(refused(|o| o.invoice.lines.swap(0, 2)), line(1, "discount"));
    assert_eq!(refused(|o| o.invoice.lines.swap(1, 2)), line(2, "discount"));
    assert_eq!(
        refused(|o| o
            .invoice
            .lines
            .iter_mut()
            .for_each(|l| l.tax_code = "109".into())),
        line(0, "tax_code")
    );
    assert_eq!(
        refused(|o| o.invoice.lines.iter_mut().for_each(|l| l.rate = None)),
        line(0, "rate")
    );
    assert_eq!(
        refused(|o| o
            .invoice
            .lines
            .iter_mut()
            .for_each(|l| l.name = "*a*".into())),
        line(0, "name")
    );
    assert_eq!(refused(|o| o.extra = "[]".into()), field("extra"));
    assert_eq!(refused(|o| o.reason = 4), field("reason"));
    assert_eq!(refused(|o| o.invoice.red = true), field("red"));
    for bad in ["x", "a@b\r\nBcc: c@d", "@", "a@b,"] {
        let one = Order {
            email: bad.into(),
            ..order.clone()
        };
        assert_eq!(
            baiwang().issue(&one, &call()).err(),
            field("email"),
            "{bad}"
        );
    }
    assert_eq!(refused(|o| o.phone = "x".into()), field("phone"));
    assert_eq!(refused(|o| o.phone = "13800138000".into()), None);
    assert_eq!(refused(|o| o.invoice.buyer.name.push('\0')), field("buyer"));
    assert_eq!(refused(|o| o.invoice.note = "a\nb".into()), None);
    let first = |quantity: &str, price: &str| {
        let mut one = order.clone();
        if let Some(line) = one.invoice.lines.first_mut() {
            (line.quantity, line.price) = (quantity.into(), price.into());
        }
        baiwang()
            .issue(&one, &call())
            .map(|r| body(&r).pointer("/detailParam/0/dj").cloned())
    };
    // The price is reckoned if only how many is known.
    assert_eq!(first("3", ""), Ok(Some("3333.3333333333".into())));
    assert_eq!(first("", ""), Ok(None));
    for (quantity, price, which) in [
        ("zwei\n", "", "quantity"),
        ("0", "", "quantity"),
        ("-2", "", "quantity"),
        ("", "5000", "quantity"),
        ("2", "4000", "price"),
        ("2", "x", "price"),
    ] {
        assert_eq!(
            first(quantity, price),
            Err(Error::BadLine(0, which)),
            "{quantity} {price}"
        );
    }
    Ok(())
}

#[test]
fn says_how_far_an_invoice_is() {
    let of = |body: Value| baiwang().looked(&answer(200, &body));
    let state = |status: Value| match of(
        json!({ "code": "0", "data": { "fpxx": { "status": status, "ycyy": "因为" } } }),
    ) {
        Answer::Done(progress) => progress,
        other => panic!("{other:?}"),
    };
    assert_eq!(state(json!("1")), Progress::Working);
    assert_eq!(state(json!(3)), Progress::Failed("因为".into()));
    assert_eq!(state(json!("1003")), Progress::Face);
    assert_eq!(state(json!("1004")), Progress::Login);
    assert_eq!(state(json!("6")), Progress::Cancelled("因为".into()));
    let Answer::Done(Progress::Issued(done)) = of(
        json!({ "code": "0", "message": "成功", "data": { "fpxx": {
        "status": "2", "fplxdm": "01", "qdfphm": "25317000000000000009", "kprq": "20250306090203", "hjje": "96.00", "hjse": "12.48", "jshj": "108.48",
        "xsfMc": "示例商贸有限公司", "xsfNsrsbh": SELLER, "xsfZh": "000111", "pdf": "https://example.com/a.pdf", "xmlurl": "https://example.com/a.xml",
        "detailParam": [{ "spmc": "笔记本", "bhsJe": "96.00", "se": "12.48", "slv": "0.13", "lslbs": "0", "spbm": "1090511010000000000" }] } } }),
    ) else {
        panic!("not issued")
    };
    assert_eq!(done.at, Some(datetime(2025, 3, 6, 9, 2, 3, 0)));
    assert_eq!(
        (done.invoice.kind, done.invoice.total),
        (Kind::Special, Some(10_848))
    );
    assert_eq!(done.invoice.seller.account, "000111");
    assert_eq!(
        done.invoice.lines.first().and_then(|l| l.rate.clone()),
        Some(Rate::Percent("13".into()))
    );
    assert_eq!(
        (done.pdf.as_str(), done.ofd.as_str()),
        ("https://example.com/a.pdf", "")
    );

    // A time that cannot be is none.
    for (at, there) in [
        ("20250306250203", false),
        ("20250306096003", false),
        ("2025-03-06 25:02:03", false),
        ("20251306010203", false),
        ("x", false),
        ("20250306090203123", true),
    ] {
        let one = of(
            json!({ "code": "0", "data": { "fpxx": { "status": "2", "qdfphm": "25317000000000000009", "kprq": at } } }),
        );
        assert!(
            matches!(one, Answer::Done(Progress::Issued(i)) if i.at.is_some() == there),
            "{at}"
        );
    }
    // Something else than we know, or an invoice without a number, is no answer.
    for data in [
        json!({ "status": "77" }),
        json!({ "status": "2" }),
        json!({}),
    ] {
        assert!(matches!(
            of(json!({ "code": "0", "data": { "fpxx": data } })),
            Answer::Unknown(_)
        ));
    }
    let taken = |status, body: Value| baiwang().taken(&answer(status, &body));
    assert_eq!(
        taken(200, json!({ "code": "0", "message": "成功" })),
        Answer::Done(())
    );
    assert!(
        matches!(taken(200, json!({ "code": "9", "renson": "税号有误" })), Answer::Refused(Why::Wrong, s) if s.text == "税号有误")
    );
    assert!(matches!(
        taken(200, json!({ "code": "9", "renson": "订单流水号重复" })),
        Answer::Unknown(_)
    ));
    assert!(matches!(
        taken(
            401,
            json!({ "message": "HMAC signature cannot be verified" })
        ),
        Answer::Refused(Why::Rights, _)
    ));
    assert!(matches!(
        taken(429, json!({})),
        Answer::Refused(Why::Often, _)
    ));
    assert!(matches!(
        taken(502, json!({ "code": "0" })),
        Answer::Unknown(_)
    ));
    assert!(matches!(taken(200, json!({})), Answer::Unknown(_)));
}

#[test]
fn takes_an_invoice_back() -> Result<(), Error> {
    let mut original = sold();
    original.number = "25317000000000000009".into();
    let all = Reversal {
        number: "A-2".into(),
        original,
        at: datetime(2025, 3, 6, 9, 2, 3, 0),
        because: Because::Mistake,
        parts: Vec::new(),
        drawer: "张三".into(),
    };
    let sent = body(&baiwang().take_back(&all, &call())?);
    let is = |sent: &Value, path: &str, what: &str| {
        assert_eq!(
            sent.pointer(path).and_then(Value::as_str),
            Some(what),
            "{path}"
        )
    };
    is(&sent, "/yfpHm", "25317000000000000009");
    is(&sent, "/ykprq", "2025-03-06 09:02:03");
    is(&sent, "/yfplxdm", "01");
    is(&sent, "/chyydm", "1");
    is(&sent, "/hjje", "-9650.00");
    is(&sent, "/hjse", "-1248.00");
    is(&sent, "/jshj", "-10898.00");
    // The discount is in the line it was for.
    is(&sent, "/detailParam/0/je", "-9600.00");
    is(&sent, "/detailParam/0/lzmxxh", "1");
    is(&sent, "/detailParam/1/lzmxxh", "3");
    is(&sent, "/detailParam/1/xh", "2");
    assert_eq!(sent.pointer("/detailParam/2"), None);

    let mut some = all.clone();
    some.because = Because::Returned;
    some.parts = vec![Part {
        line: 0,
        amount: 100_000,
        tax: 13_000,
    }];
    let sent = body(&baiwang().take_back(&some, &call())?);
    is(&sent, "/chyydm", "2");
    is(&sent, "/jshj", "-1130.00");
    for (line, amount, tax) in [
        (1, 1, 0),
        (9, 1, 0),
        (0, 960_001, 0),
        (0, 0, 0),
        (0, 1, 999_999),
    ] {
        some.parts = vec![Part { line, amount, tax }];
        assert_eq!(
            baiwang().take_back(&some, &call()).err(),
            Some(Error::BadField("parts"))
        );
    }
    // Its tax has to be its share.
    some.parts = vec![Part {
        line: 0,
        amount: 100_000,
        tax: 1,
    }];
    assert_eq!(
        baiwang().take_back(&some, &call()).err(),
        Some(Error::BadField("parts"))
    );
    some.parts = vec![Part {
        line: 2,
        amount: 5_000,
        tax: 0,
    }];
    assert!(baiwang().take_back(&some, &call()).is_ok());
    some.parts = vec![
        Part {
            line: 0,
            amount: 1,
            tax: 0
        };
        2
    ];
    assert_eq!(
        baiwang().take_back(&some, &call()).err(),
        Some(Error::BadField("parts"))
    );

    let of =
        |data: Value| baiwang().looked_back(&answer(200, &json!({ "code": "0", "data": data })));
    assert_eq!(
        of(json!({ "status": "2" })),
        Answer::Done(Progress::Agreement)
    );
    assert!(
        matches!(of(json!({ "status": "3", "hzqrxxztDm": "07" })), Answer::Done(Progress::Cancelled(why)) if why.contains("72"))
    );
    assert!(
        matches!(of(json!({ "status": "4", "qdfphm": "25317000000000000010", "kprq": "2025-03-07 08:00:00" })), Answer::Done(Progress::Issued(i)) if i.invoice.red && i.at.is_some())
    );
    Ok(())
}

#[test]
fn asks_for_what_else_is_needed() -> Result<(), Error> {
    let keys = BaiwangKeys {
        id: "key".into(),
        secret: "s".into(),
        address: "http://10.0.0.1:8080/x/agentiscloud/".into(),
        ..BaiwangKeys::default()
    };
    let bare = Baiwang::new(&keys)?;
    let request = bare.company("示例商贸有限公司", SELLER, &call())?;
    assert_eq!(
        request.uri(),
        "http://10.0.0.1:8080/x/agentiscloud/cloud/queryUniqueSign"
    );
    assert_eq!(
        bare.found(&answer(
            200,
            &json!({ "code": "0", "data": { "qyId": "16" } })
        )),
        Answer::Done("16".into())
    );
    assert!(matches!(
        bare.found(&answer(200, &json!({ "code": "0", "data": {} }))),
        Answer::Unknown(_)
    ));
    assert_eq!(
        bare.look("A-1", &call()).err(),
        Some(Error::BadKey("company"))
    );
    for address in ["ftp://a", "nonsense", "https://a@b/x", "https://a/x?y=1"] {
        let keys = BaiwangKeys {
            address: address.into(),
            ..keys.clone()
        };
        assert_eq!(
            Baiwang::new(&keys).err(),
            Some(Error::BadKey("address")),
            "{address}"
        );
    }

    let sent = body(&baiwang().face("A-1", SELLER, &call())?);
    assert_eq!(sent.pointer("/nsrsbh"), Some(&SELLER.into()));
    assert_eq!(
        baiwang().faced(&answer(
            200,
            &json!({ "code": "0", "data": { "status": "0", "ewm": "https://example.com/q" } })
        )),
        Answer::Done("https://example.com/q".into())
    );
    assert!(matches!(
        baiwang().faced(&answer(
            200,
            &json!({ "code": "0", "data": { "status": "-1", "ewm": "x" } })
        )),
        Answer::Unknown(_)
    ));

    let told = |body: Value| baiwang_told(STANDARD.encode(body.to_string()).as_bytes());
    assert_eq!(
        told(json!({ "ywlxdm": "fpkj", "ddlsh": "A-1", "status": "1" })),
        Ok("A-1".into())
    );
    assert_eq!(told(json!({ "ddlsh": "../x" })), Err(Error::Damaged));
    assert_eq!(baiwang_told(b"%%%"), Err(Error::Damaged));
    assert!(serde_json::from_str::<Value>(BAIWANG_TOLD).is_ok());
    // Nothing secret is shown.
    assert_eq!(format!("{:?}", baiwang()), "Baiwang(api.baiwangjs.com)");
    Ok(())
}

#[test]
fn reckons_the_tax() -> Result<(), Error> {
    let percent = |p: &str| Rate::Percent(p.into());
    assert_eq!(china::split_tax(100, &percent("13")), Some((88, 12)));
    assert_eq!(china::split_tax(-100, &percent("13")), Some((-88, -12)));
    assert_eq!(
        china::split_tax(10_050, &percent("0.5")),
        Some((10_000, 50))
    );
    assert!(china::split_tax(i64::MAX, &percent("20")).is_some());
    for odd in ["", "x", "-1", "21", "1.2345", "0.13"] {
        assert_eq!(china::split_tax(1, &percent(odd)), None, "{odd}");
    }
    let mut one = sold();
    assert_eq!(
        (one.net, one.tax, one.total),
        (Some(965_000), Some(124_800), Some(1_089_800))
    );
    assert_eq!(one.words, "壹万零捌佰玖拾捌圆整");
    let before = one.clone();
    if let Some(line) = one.lines.last_mut() {
        line.amount = None;
    }
    let broken = one.clone();
    assert_eq!(one.add_up(), Err(Error::BadLine(2, "amount")));
    assert_eq!(one, broken);
    one = before;
    for line in &mut one.lines {
        line.amount = Some(i64::MAX);
    }
    assert_eq!(one.add_up(), Err(Error::TooLarge));
    Ok(())
}
