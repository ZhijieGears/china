use std::io::Write as _;

use china::{
    Doubt, Error, Invoice, Kind, Rate, Word, invoice_from_code, invoice_from_words, read_invoice,
};
use flate2::Compression;
use flate2::write::DeflateEncoder;
use jiff::civil::{date, time};

const MOST: usize = 1 << 20;
/// Made up; their check digits are right.
const BUYER: &str = "911101080000000194";
const SELLER: &str = "91310115000000027G";

fn einvoice(kind: &str, red: &str, body: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<EInvoice><Header><EIid>25117000000000000017</EIid><EInvoiceTag>SWEI3200</EInvoiceTag><Version>0.2</Version>
<InherentLabel><InIssuType><LabelCode>{red}</LabelCode><LabelName>x</LabelName></InIssuType>
<EInvoiceType><LabelCode>01</LabelCode><LabelName>电子发票</LabelName></EInvoiceType>
<GeneralOrSpecialVAT><LabelCode>{kind}</LabelCode></GeneralOrSpecialVAT></InherentLabel></Header>
<EInvoiceData>{body}</EInvoiceData>
<TaxSupervisionInfo><InvoiceNumber>25117000000000000017</InvoiceNumber><IssueTime>2025-03-05 10:11:12</IssueTime></TaxSupervisionInfo></EInvoice>"#
    )
}

fn parties() -> String {
    format!(
        "<SellerInformation><SellerIdNum>{SELLER}</SellerIdNum><SellerName>示例餐饮（上海）有限公司</SellerName><SellerAddr>甲路1号</SellerAddr><SellerTelNum>021-00000000</SellerTelNum><SellerBankName>示例银行</SellerBankName><SellerBankAccNum>000111</SellerBankAccNum></SellerInformation>
         <BuyerInformation><BuyerIdNum>{BUYER}</BuyerIdNum><BuyerName>示例科技&amp;发展有限公司</BuyerName></BuyerInformation>"
    )
}

fn special() -> String {
    einvoice("01", "Y", &format!(
        "{}<BasicInformation><TotalAmWithoutTax>9600.00</TotalAmWithoutTax><TotalTaxAm>1248.00</TotalTaxAm><TotalTax-includedAmount>10848.00</TotalTax-includedAmount><TotalTax-includedAmountInChinese>壹万零捌佰肆拾捌圆整</TotalTax-includedAmountInChinese><Drawer>张三</Drawer></BasicInformation>
         <IssuItemInformation><ItemName>*电子计算机*笔记本</ItemName><SpecMod>X1</SpecMod><MeaUnits>台</MeaUnits><Quantity>2</Quantity><UnPrice>5000</UnPrice><Amount>1.0E4</Amount><TaxRate>0.13</TaxRate><ComTaxAm>1300.00</ComTaxAm><TotaltaxIncludedAmount>11300.00</TotaltaxIncludedAmount><TaxClassificationCode>1090511010000000000</TaxClassificationCode></IssuItemInformation>
         <IssuItemInformation><ItemName>*电子计算机*笔记本</ItemName><Amount>-400.00</Amount><TaxRate>0.13</TaxRate><ComTaxAm>-52.00</ComTaxAm></IssuItemInformation>
         <AdditionalInformation><Remark>合同 A-1</Remark></AdditionalInformation>",
        parties()
    ))
}

#[test]
fn reads_the_xml_of_the_tax_office() -> Result<(), Error> {
    let invoice = read_invoice(special().as_bytes(), MOST)?;
    assert_eq!(invoice.kind, Kind::Special);
    assert_eq!(invoice.number, "25117000000000000017");
    assert_eq!(invoice.date, Some(date(2025, 3, 5)));
    assert_eq!(
        (invoice.net, invoice.tax, invoice.total),
        (Some(960_000), Some(124_800), Some(1_084_800))
    );
    assert_eq!(invoice.buyer.name, "示例科技&发展有限公司");
    assert_eq!(invoice.seller.tax_number, SELLER);
    assert_eq!(invoice.seller.phone, "021-00000000");
    assert_eq!(invoice.seller.account, "000111");
    assert_eq!(
        (invoice.drawer.as_str(), invoice.note.as_str()),
        ("张三", "合同 A-1")
    );
    assert!(!invoice.red);
    let [first, second] = invoice.lines.as_slice() else {
        panic!("{:?}", invoice.lines)
    };
    assert_eq!(first.name, "*电子计算机*笔记本");
    // As Java writes a large number.
    assert_eq!(first.amount, Some(1_000_000));
    assert_eq!(first.rate, Some(Rate::Percent("13".into())));
    assert_eq!(
        (
            first.quantity.as_str(),
            first.price.as_str(),
            first.unit.as_str()
        ),
        ("2", "5000", "台")
    );
    assert_eq!(first.tax_code, "1090511010000000000");
    assert_eq!(second.amount, Some(-40_000));
    assert_eq!(invoice.doubts(), []);
    Ok(())
}

#[test]
fn reads_one_that_takes_another_back() -> Result<(), Error> {
    let body = format!(
        "{}<BasicInformation><TotalAmWithoutTax>-100.00</TotalAmWithoutTax><TotalTaxAm>0.00</TotalTaxAm><TotalTax-includedAmount>-100.00</TotalTax-includedAmount><TotalTax-includedAmountInChinese>（负数）壹佰圆整</TotalTax-includedAmountInChinese></BasicInformation>
         <IssuItemInformation><ItemName>*餐饮服务*餐费</ItemName><Amount>-100.00</Amount><TaxRate>免税</TaxRate><ComTaxAm>***</ComTaxAm></IssuItemInformation>",
        parties()
    );
    let invoice = read_invoice(einvoice("02", "N", &body).as_bytes(), MOST)?;
    assert!(invoice.red);
    assert_eq!(invoice.kind, Kind::Ordinary);
    assert_eq!(
        invoice.lines.first().and_then(|l| l.rate.clone()),
        Some(Rate::Exempt)
    );
    assert_eq!(invoice.lines.first().and_then(|l| l.tax), None);
    assert_eq!(invoice.doubts(), []);
    Ok(())
}

#[test]
fn reads_tickets() -> Result<(), Error> {
    let rail = r#"<rai:xbrl xmlns:rai="x"><rai:ElectronicInvoiceRailwayETicketNumber>25119110010000000001</rai:ElectronicInvoiceRailwayETicketNumber>
<rai:TypeOfInvoice>电子发票（铁路电子客票）</rai:TypeOfInvoice><rai:DateOfIssue>2025-01-08</rai:DateOfIssue>
<rai:DepartureStation>北京  南</rai:DepartureStation><rai:DestinationStation>上海虹桥</rai:DestinationStation><rai:TrainNumber>G1</rai:TrainNumber>
<rai:TravelDate>2025-01-06</rai:TravelDate><rai:DepartureTime>09:00</rai:DepartureTime><rai:Carriage>06</rai:Carriage><rai:Seat>13D</rai:Seat>
<rai:Fare>662.00</rai:Fare><rai:TotalAmountExcludingTax>607.34</rai:TotalAmountExcludingTax><rai:TaxAmount>54.66</rai:TaxAmount>
<rai:NameOfPassenger>李四</rai:NameOfPassenger><rai:PassengerIdNumber>1101011990****0011</rai:PassengerIdNumber>
<rai:NameOfPurchaser>示例科技有限公司</rai:NameOfPurchaser></rai:xbrl>"#;
    let invoice = read_invoice(rail.as_bytes(), MOST)?;
    assert_eq!(invoice.kind, Kind::Rail);
    assert_eq!(
        (invoice.net, invoice.tax, invoice.total),
        (Some(60_734), Some(5_466), Some(66_200))
    );
    let trip = invoice.trip.ok_or(Error::Damaged)?;
    assert_eq!((trip.passenger.as_str(), trip.fare), ("李四", Some(66_200)));
    let leg = trip.legs.first().ok_or(Error::Damaged)?;
    assert_eq!(
        (leg.from.as_str(), leg.to.as_str(), leg.number.as_str()),
        ("北京 南", "上海虹桥", "G1")
    );
    assert_eq!(
        (leg.date, leg.time),
        (Some(date(2025, 1, 6)), Some(time(9, 0, 0, 0)))
    );
    assert_eq!(leg.seat, "0613D");

    let air = r#"<x:xbrl xmlns:x="x"><x:ElectronicInvoiceAirTransportReceiptNumber>25997000000000000001</x:ElectronicInvoiceAirTransportReceiptNumber>
<x:DateOfIssue>2025-02-01</x:DateOfIssue><x:NameOfPassenger>李四</x:NameOfPassenger><x:ETicketNumber>999-0000000001</x:ETicketNumber>
<x:DetailInformationOfAirTicketTuple><x:DepartureStation>北京</x:DepartureStation><x:DestinationStation>厦门</x:DestinationStation><x:Carrier>示例航空</x:Carrier><x:Flight>XX0001</x:Flight><x:CarrierDate>2025年1月30日</x:CarrierDate></x:DetailInformationOfAirTicketTuple>
<x:DetailInformationOfAirTicketTuple><x:DepartureStation>厦门</x:DepartureStation><x:DestinationStation>北京</x:DestinationStation><x:Carrier>示例航空</x:Carrier><x:Flight>XX0002</x:Flight></x:DetailInformationOfAirTicketTuple>
<x:Fare>1000.00</x:Fare><x:FuelSurcharge>40.00</x:FuelSurcharge><x:CivilAviationDevelopmentFund>50.00</x:CivilAviationDevelopmentFund>
<x:VatTaxAmount>93.60</x:VatTaxAmount><x:TotalAmount>1183.60</x:TotalAmount></x:xbrl>"#;
    let invoice = read_invoice(air.as_bytes(), MOST)?;
    assert_eq!(
        (invoice.kind, invoice.total, invoice.tax),
        (Kind::Air, Some(118_360), Some(9_360))
    );
    let trip = invoice.trip.ok_or(Error::Damaged)?;
    assert_eq!(
        (trip.legs.len(), trip.fuel, trip.fund),
        (2, Some(4_000), Some(5_000))
    );
    Ok(())
}

#[test]
fn says_what_does_not_fit() -> Result<(), Error> {
    let good = read_invoice(special().as_bytes(), MOST)?;
    let doubts = |change: fn(&mut Invoice)| {
        let mut one = good.clone();
        change(&mut one);
        one.doubts()
    };
    assert_eq!(doubts(|i| i.net = Some(1)), [Doubt::Net, Doubt::Total]);
    assert_eq!(doubts(|i| i.tax = None), [Doubt::Total]);
    assert_eq!(doubts(|i| i.tax = Some(1)), [Doubt::Tax, Doubt::Total]);
    assert_eq!(doubts(|i| i.words = "壹圆整".into()), [Doubt::Words]);
    assert_eq!(doubts(|i| i.words = "?".into()), [Doubt::Words]);
    assert_eq!(doubts(|i| i.number.push('1')), [Doubt::Number]);
    assert_eq!(doubts(|i| i.code = "0110".into()), [Doubt::Number]);
    assert_eq!(
        doubts(|i| i.buyer.tax_number = "911101080000000149".into()),
        [Doubt::Buyer]
    );
    assert_eq!(
        doubts(|i| i.seller.tax_number = "1".into()),
        [Doubt::Seller]
    );
    assert_eq!(
        doubts(|i| {
            i.number.clear();
            i.date = None;
            i.buyer.name.clear();
        }),
        [
            Doubt::Missing("number"),
            Doubt::Missing("date"),
            Doubt::Missing("buyer")
        ]
    );
    let line = |i: &mut Invoice, f: fn(&mut china::Line)| i.lines.first_mut().map(f);
    let mut one = good.clone();
    line(&mut one, |l| l.price = "5001".into());
    assert_eq!(one.doubts(), [Doubt::LineAmount(0)]);
    line(&mut one, |l| {
        l.price = "5000".into();
        l.rate = Some(Rate::Percent("9".into()));
    });
    assert_eq!(one.doubts(), [Doubt::LineTax(0)]);
    // The largest numbers do no harm.
    one.net = Some(i64::MIN);
    one.total = Some(i64::MIN);
    one.red = true;
    assert!(one.doubts().contains(&Doubt::Words));
    Ok(())
}

#[test]
fn reads_the_qr_code() -> Result<(), Error> {
    let new = invoice_from_code("01,32,,25117000000000000017,113.5,20250305,,A1B2")?;
    assert_eq!(
        (new.kind, new.total, new.net),
        (Kind::Ordinary, Some(11_350), None)
    );
    let old =
        invoice_from_code(" 01,04,1100000000,00000001,100.00,20200102,00000000000000123456,A1B2,")?;
    assert_eq!(
        (old.kind, old.net, old.total),
        (Kind::Ordinary, Some(10_000), None)
    );
    assert_eq!(old.check_code, "00000000000000123456");
    for (text, error) in [
        ("https://example.com", Error::NotInvoice),
        ("", Error::NotInvoice),
        (
            "02,32,,25117000000000000017,113.5,20250305",
            Error::NotInvoice,
        ),
        (
            "01,32,,2511700000000000001,113.5,20250305",
            Error::NotInvoice,
        ),
        ("01,32,,25117000000000000017,x,20250305", Error::Damaged),
        ("01,32,,25117000000000000017,1,20251305", Error::Damaged),
    ] {
        assert_eq!(invoice_from_code(text), Err(error), "{text}");
    }
    Ok(())
}

/// An archive, packed as others pack it.
fn zip(files: &[(&str, &[u8])]) -> Vec<u8> {
    let (mut out, mut list) = (Vec::new(), Vec::new());
    for (name, bytes) in files {
        let mut packer = DeflateEncoder::new(Vec::new(), Compression::default());
        packer.write_all(bytes).expect("memory");
        let packed = packer.finish().expect("memory");
        let at = out.len() as u32;
        let mut head = Vec::new();
        head.extend_from_slice(&[20, 0, 0, 8, 8, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        head.extend_from_slice(&(packed.len() as u32).to_le_bytes());
        head.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
        head.extend_from_slice(&(name.len() as u16).to_le_bytes());
        head.extend_from_slice(&[0, 0]);
        out.extend_from_slice(b"PK\x03\x04");
        out.extend_from_slice(&head);
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(&packed);
        list.extend_from_slice(b"PK\x01\x02\x14\x00");
        list.extend_from_slice(&head);
        list.extend_from_slice(&[0; 10]);
        list.extend_from_slice(&at.to_le_bytes());
        list.extend_from_slice(name.as_bytes());
    }
    let (at, count) = (out.len() as u32, files.len() as u16);
    out.extend_from_slice(&list);
    out.extend_from_slice(b"PK\x05\x06\0\0\0\0");
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&(list.len() as u32).to_le_bytes());
    out.extend_from_slice(&at.to_le_bytes());
    out.extend_from_slice(&[0, 0]);
    out
}

const START: &[u8] = "<ofd:OFD xmlns:ofd=\"http://www.ofdspec.org/2016\"><ofd:DocBody><ofd:DocInfo><ofd:CustomDatas><ofd:CustomData Name=\"发票号码\">00000001</ofd:CustomData><ofd:CustomData Name=\"合计税额\">6.00</ofd:CustomData></ofd:CustomDatas></ofd:DocInfo><ofd:DocRoot>Doc_0/Document.xml</ofd:DocRoot></ofd:DocBody></ofd:OFD>".as_bytes();
const DOCUMENT: &[u8] = br#"<ofd:Document xmlns:ofd="http://www.ofdspec.org/2016"><ofd:CommonData><ofd:TemplatePage ID="1" BaseLoc="Tpls/T.xml"/></ofd:CommonData><ofd:Pages><ofd:Page ID="2" BaseLoc="Pages/P.xml"/></ofd:Pages><ofd:CustomTags>Tags/CustomTags.xml</ofd:CustomTags></ofd:Document>"#;

#[test]
fn reads_ofd() -> Result<(), Error> {
    let xml = special();
    let whole = zip(&[
        ("OFD.xml", START),
        ("Doc_0/Document.xml", DOCUMENT),
        ("Doc_0/Attachs/invoice.xml", xml.as_bytes()),
    ]);
    assert_eq!(
        read_invoice(&whole, MOST)?,
        read_invoice(xml.as_bytes(), MOST)?
    );

    // Without a file inside: only words on the page, and marks that say which is which.
    let text = |id: u8, x: u8, y: u8, t: &str| {
        format!(
            r#"<ofd:TextObject ID="{id}" Boundary="{x} {y} 90 5" Font="1" Size="3"><ofd:TextCode X="0" Y="3" DeltaX="g 30 3">{t}</ofd:TextCode></ofd:TextObject>"#
        )
    };
    let page = format!(
        r#"<ofd:Page xmlns:ofd="http://www.ofdspec.org/2016"><ofd:Template TemplateID="1"/><ofd:Content><ofd:Layer>{}{}{}{}</ofd:Layer></ofd:Content></ofd:Page>"#,
        text(10, 30, 30, "示例科技有限公司"),
        text(11, 160, 90, "100.00"),
        text(12, 30, 60, "*餐饮服务*餐费"),
        text(13, 170, 10, "2020年01月02日"),
    );
    let template = format!(
        r#"<ofd:Page xmlns:ofd="http://www.ofdspec.org/2016"><ofd:Content><ofd:Layer>{}</ofd:Layer></ofd:Content></ofd:Page>"#,
        text(9, 70, 5, "北京增值税电子普通发票")
    );
    let list = br#"<ofd:CustomTags xmlns:ofd="http://www.ofdspec.org/2016"><ofd:CustomTag><ofd:FileLoc>CustomTag.xml</ofd:FileLoc></ofd:CustomTag></ofd:CustomTags>"#;
    let mark = |name: &str, id: u8| {
        format!(r#"<{name}><ofd:ObjectRef PageRef="2">{id}</ofd:ObjectRef></{name}>"#)
    };
    let marks = format!(
        r#"<eInvoice xmlns:ofd="http://www.ofdspec.org/2016">{}<Buyer>{}</Buyer>{}<GoodsInfos>{}</GoodsInfos></eInvoice>"#,
        mark("IssueDate", 13),
        mark("BuyerName", 10),
        mark("TaxExclusiveTotalAmount", 11),
        mark("Item", 12)
    );
    let bare = zip(&[
        ("OFD.xml", START),
        ("Doc_0/Document.xml", DOCUMENT),
        ("Doc_0/Pages/P.xml", page.as_bytes()),
        ("Doc_0/Tpls/T.xml", template.as_bytes()),
        ("Doc_0/Tags/CustomTags.xml", list),
        ("Doc_0/Tags/CustomTag.xml", marks.as_bytes()),
    ]);
    let invoice = read_invoice(&bare, MOST)?;
    assert_eq!(
        (invoice.kind, invoice.number.as_str()),
        (Kind::Ordinary, "00000001")
    );
    assert_eq!(invoice.buyer.name, "示例科技有限公司");
    assert_eq!(invoice.date, Some(date(2020, 1, 2)));
    assert_eq!(
        (invoice.net, invoice.tax, invoice.total),
        (Some(10_000), Some(600), Some(10_600))
    );
    assert_eq!(
        invoice.lines.first().map(|l| l.name.as_str()),
        Some("*餐饮服务*餐费")
    );
    Ok(())
}

#[test]
fn refuses_what_is_no_invoice_or_does_harm() {
    let xml = special();
    let read = |bytes: &[u8]| read_invoice(bytes, MOST).map(|i| i.number);
    assert_eq!(read(b""), Err(Error::NotInvoice));
    assert_eq!(read(b"%PDF-1.7"), Err(Error::NotInvoice));
    assert_eq!(read(b"<html><body/></html>"), Err(Error::NotInvoice));
    assert_eq!(read(b"<EInvoice></EInvoice>"), Err(Error::NotInvoice));
    assert_eq!(read(b"<EInvoice><a></EInvoice>"), Err(Error::Damaged));
    assert_eq!(read(b"PK\x03\x04"), Err(Error::Damaged));
    assert_eq!(read(b"<!DOCTYPE a [<!ENTITY b SYSTEM \"file:///etc/passwd\">]><EInvoice><EIid>&b;</EIid></EInvoice>"), Err(Error::NotInvoice));
    assert_eq!(
        read(b"<EInvoice><EIid>&b;</EIid></EInvoice>"),
        Err(Error::Damaged)
    );
    let deep = format!(
        "<EInvoice>{}{}</EInvoice>",
        "<a>".repeat(100_000),
        "</a>".repeat(100_000)
    );
    assert_eq!(read(deep.as_bytes()), Err(Error::Damaged));
    assert_eq!(
        read(xml.replace("9600.00", "viel").as_bytes()),
        Err(Error::Damaged)
    );
    assert_eq!(read_invoice(xml.as_bytes(), 100), Err(Error::TooLarge));

    // Little that unpacks to much.
    let much = vec![b' '; MOST * 2];
    let bomb = zip(&[("OFD.xml", &much)]);
    assert!(bomb.len() < 10_000);
    assert_eq!(read(&bomb), Err(Error::TooLarge));
    assert_eq!(
        read(&zip(&[("word/document.xml", b"<a/>")])),
        Err(Error::NotInvoice)
    );
    let two = String::from_utf8_lossy(START).replace(
        "</ofd:OFD>",
        "<ofd:DocBody><ofd:DocRoot>Doc_1/Document.xml</ofd:DocRoot></ofd:DocBody></ofd:OFD>",
    );
    assert_eq!(
        read(&zip(&[("OFD.xml", two.as_bytes())])),
        Err(Error::Several)
    );
    let other = xml.replace("25117000000000000017", "25117000000000000018");
    let two = zip(&[
        ("OFD.xml", START),
        ("Doc_0/Attachs/a.xml", xml.as_bytes()),
        ("Doc_0/Attachs/b.xml", other.as_bytes()),
    ]);
    assert_eq!(read(&two), Err(Error::Several));
    // The words around it instead of a page.
    let empty = zip(&[("OFD.xml", START)]);
    assert_eq!(read(&empty), Err(Error::Damaged));
}

#[test]
fn never_falls_over_broken_files() {
    let xml = special();
    let file = zip(&[
        ("OFD.xml", START),
        ("Doc_0/Document.xml", DOCUMENT),
        ("Doc_0/Attachs/a.xml", xml.as_bytes()),
    ]);
    for whole in [xml.as_bytes(), file.as_slice()] {
        for end in (0..whole.len()).step_by(7) {
            let _ = read_invoice(whole.get(..end).unwrap_or_default(), MOST);
        }
        // A byte changed here and there, always the same ones.
        let mut seed = 1_u32;
        for _ in 0..3000 {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            let mut broken = whole.to_vec();
            if let Some(byte) = broken.get_mut(seed as usize / 7 % whole.len()) {
                *byte = (seed >> 24) as u8;
            }
            let _ = read_invoice(&broken, MOST);
        }
    }
}

fn words(all: &[(f64, f64, &str)]) -> Vec<Word> {
    let wide = |t: &str| {
        t.chars()
            .map(|c| if c.is_ascii() { 1.6 } else { 3.2 })
            .sum()
    };
    all.iter()
        .map(|(left, top, text)| Word {
            page: 0,
            text: (*text).to_owned(),
            left: *left,
            top: *top,
            width: wide(text),
            height: 3.2,
        })
        .collect()
}

const NEW: &[(f64, f64, &str)] = &[
    (57.0, 8.4, "电子发票（普通发票）"),
    (155.0, 11.3, "发票号码："),
    (171.0, 11.3, "25117000000000000017"),
    (155.0, 17.5, "开票日期："),
    (171.0, 17.5, "2025年03月05日"),
    (5.5, 32.5, "购"),
    (5.5, 35.9, "买"),
    (5.5, 39.4, "方"),
    (5.5, 42.9, "信"),
    (5.5, 46.4, "息"),
    (106.0, 32.5, "销"),
    (106.0, 35.9, "售"),
    (106.0, 39.4, "方"),
    (106.0, 42.9, "信"),
    (106.0, 46.4, "息"),
    (11.9, 34.2, "名称："),
    (21.0, 34.2, "示例科技有限公司"),
    (112.4, 34.2, "名称："),
    (121.4, 34.2, "示例出行（上海）有限公司"),
    (11.9, 44.2, "统一社会信用代码/纳税人识别号："),
    (56.0, 44.2, BUYER),
    (112.4, 44.2, "统一社会信用代码/纳税人识别号："),
    (157.0, 44.2, SELLER),
    (16.0, 53.2, "项目名称"),
    (47.0, 53.2, "规格型号"),
    (72.0, 53.2, "单位"),
    (92.0, 53.2, "数量"),
    (115.0, 53.2, "单价"),
    (140.0, 53.2, "金额"),
    (156.0, 53.2, "税率/征收率"),
    (192.0, 53.2, "税额"),
    (6.0, 58.0, "*运输服务*客运"),
    (47.0, 58.0, "无"),
    (73.0, 58.0, "次"),
    (94.0, 58.0, "1"),
    (112.0, 58.0, "100.00"),
    (138.0, 58.0, "100.00"),
    (163.0, 58.0, "3%"),
    (194.0, 58.0, "3.00"),
    // The name goes on in the next line.
    (6.0, 62.0, "服务费"),
    (6.0, 66.0, "*运输服务*客运"),
    (138.0, 66.0, "-10.00"),
    (163.0, 66.0, "3%"),
    (194.0, 66.0, "-0.30"),
    (16.0, 90.0, "合"),
    (30.0, 90.0, "计"),
    (138.0, 90.0, "¥90.00"),
    (194.0, 90.0, "¥2.70"),
    (16.0, 97.0, "价税合计（大写）"),
    (60.0, 97.0, "玖拾贰圆柒角整"),
    (145.0, 97.0, "（小写）"),
    (160.0, 97.0, "¥92.70"),
    (6.0, 109.5, "备"),
    (6.0, 115.1, "注"),
    (11.5, 108.0, "合同 A-1"),
    (11.5, 112.0, "第二行"),
    (19.5, 130.0, "开票人："),
    (33.2, 130.0, "张三"),
];

#[test]
fn reads_the_words_of_a_new_page() -> Result<(), Error> {
    let invoice = invoice_from_words(&words(NEW))?;
    assert_eq!(
        (invoice.kind, invoice.number.as_str()),
        (Kind::Ordinary, "25117000000000000017")
    );
    assert_eq!(invoice.date, Some(date(2025, 3, 5)));
    assert_eq!(
        (
            invoice.buyer.name.as_str(),
            invoice.buyer.tax_number.as_str()
        ),
        ("示例科技有限公司", BUYER)
    );
    assert_eq!(
        (
            invoice.seller.name.as_str(),
            invoice.seller.tax_number.as_str()
        ),
        ("示例出行（上海）有限公司", SELLER)
    );
    assert_eq!(
        (invoice.net, invoice.tax, invoice.total),
        (Some(9_000), Some(270), Some(9_270))
    );
    let [first, second] = invoice.lines.as_slice() else {
        panic!("{:?}", invoice.lines)
    };
    assert_eq!(first.name, "*运输服务*客运服务费");
    assert_eq!(
        (
            first.spec.as_str(),
            first.unit.as_str(),
            first.quantity.as_str()
        ),
        ("无", "次", "1")
    );
    assert_eq!((second.amount, second.tax), (Some(-1_000), Some(-30)));
    assert_eq!(invoice.drawer, "张三");
    assert!(invoice.note.contains("第二行"), "{}", invoice.note);
    assert_eq!(invoice.doubts(), []);
    Ok(())
}

#[test]
fn reads_the_words_of_an_old_page() -> Result<(), Error> {
    let old = words(&[
        (68.9, 8.1, "北京增值税电子普通发票"),
        (152.5, 8.2, "发票代码:"),
        (170.0, 8.2, "011002500111"),
        (152.5, 13.3, "发票号码:"),
        (170.0, 13.3, "00000001"),
        (152.5, 18.2, "开票日期:"),
        (170.0, 18.2, "2020 年 01 月 02 日"),
        (152.5, 23.3, "校"),
        (157.3, 23.4, "验"),
        (161.7, 23.5, "码:"),
        (170.0, 23.4, "00000 00000 00001 23456"),
        (10.1, 32.6, "购"),
        (10.1, 38.0, "买"),
        (10.1, 43.8, "方"),
        (17.0, 30.5, "名"),
        (32.9, 30.5, "称:"),
        (40.0, 30.5, "示例科技有限公司"),
        (17.0, 35.4, "纳税人识别号:"),
        (40.0, 35.4, BUYER),
        (123.4, 33.1, "密"),
        (123.4, 38.5, "码"),
        (123.4, 44.3, "区"),
        (130.0, 31.0, "0339<4>+-*/99"),
        (130.0, 36.0, "8<+7>12-/*3"),
        (14.6, 52.5, "货物或应税劳务、服务名称"),
        (66.8, 52.5, "规格型号"),
        (88.7, 52.5, "单位"),
        (103.2, 52.5, "数"),
        (109.5, 52.5, "量"),
        (123.6, 52.5, "单"),
        (130.0, 52.5, "价"),
        (146.6, 52.5, "金"),
        (152.9, 52.5, "额"),
        (170.2, 52.5, "税率"),
        (187.5, 52.5, "税"),
        (193.8, 52.5, "额"),
        (8.8, 57.0, "*餐饮服务*餐费"),
        (114.9, 57.0, "1"),
        (127.1, 57.0, "100.00"),
        (156.4, 57.0, "100.00"),
        (173.2, 57.0, "免税"),
        (199.8, 57.0, "***"),
        (25.8, 91.3, "合"),
        (38.5, 91.3, "计"),
        (153.4, 91.3, "￥100.00"),
        (197.1, 91.3, "***"),
        (21.5, 97.6, "价税合计（大写）"),
        (64.9, 97.6, "壹佰圆整"),
        (164.0, 97.6, "（小写）"),
        (180.0, 97.6, "￥100.00"),
        (9.9, 106.7, "销"),
        (9.9, 112.1, "售"),
        (9.9, 117.4, "方"),
        (17.0, 104.5, "名"),
        (32.9, 104.5, "称:"),
        (40.0, 104.5, "示例餐饮有限公司"),
        (17.0, 109.1, "纳税人识别号:"),
        (40.0, 109.1, SELLER),
        (17.0, 114.1, "地 址、电 话:"),
        (40.0, 114.1, "甲路1号 021-00000000"),
        (17.0, 118.9, "开户行及账号:"),
        (40.0, 118.9, "示例银行 000111"),
        (10.9, 124.9, "收款人:"),
        (28.2, 124.9, "张三"),
        (69.5, 124.9, "复核:"),
        (81.8, 124.9, "李四"),
        (112.2, 124.9, "开票人:"),
        (129.4, 124.9, "王五"),
    ]);
    let invoice = invoice_from_words(&old)?;
    assert_eq!(
        (invoice.code.as_str(), invoice.number.as_str()),
        ("011002500111", "00000001")
    );
    assert_eq!(invoice.check_code, "00000000000000123456");
    assert_eq!(
        (invoice.date, invoice.total, invoice.net),
        (Some(date(2020, 1, 2)), Some(10_000), Some(10_000))
    );
    assert_eq!(
        (invoice.buyer.name.as_str(), invoice.seller.name.as_str()),
        ("示例科技有限公司", "示例餐饮有限公司")
    );
    assert_eq!(invoice.seller.tax_number, SELLER);
    assert_eq!(
        (
            invoice.payee.as_str(),
            invoice.reviewer.as_str(),
            invoice.drawer.as_str()
        ),
        ("张三", "李四", "王五")
    );
    assert_eq!(
        invoice.lines.first().and_then(|l| l.rate.clone()),
        Some(Rate::Exempt)
    );
    assert_eq!(invoice.doubts(), []);
    Ok(())
}

#[test]
fn reads_the_words_of_red_ones_and_of_trades() -> Result<(), Error> {
    let mut all: Vec<(f64, f64, &str)> = NEW
        .iter()
        .copied()
        .filter(|w| !matches!(w.2, "合同 A-1" | "第二行" | "规格型号" | "无"))
        .collect();
    all.push((
        11.5,
        108.0,
        "被红冲蓝字数电发票号码：25117000000000000011 红字发票信息确认单编号：1101",
    ));
    // A column of the trade, and its value.
    all.push((44.0, 53.2, "车牌号"));
    all.push((44.0, 58.0, "京A00001"));
    let invoice = invoice_from_words(&words(&all))?;
    assert_eq!(invoice.replaces, "25117000000000000011");
    assert!(invoice.red);
    assert!(
        invoice
            .more
            .contains(&("车牌号".to_owned(), "京A00001".to_owned())),
        "{:?}",
        invoice.more
    );
    Ok(())
}

#[test]
fn reads_the_words_of_a_train_ticket() -> Result<(), Error> {
    let page = words(&[
        (57.0, 8.4, "电子发票（铁路电子客票）"),
        (10.0, 15.0, "发票号码:25119110010000000001"),
        (150.0, 15.0, "开票日期:2025年01月08日"),
        (20.0, 30.0, "北京南站"),
        (90.0, 30.0, "G1"),
        (150.0, 30.0, "上海虹桥站"),
        (20.0, 40.0, "2025年01月06日"),
        (60.0, 40.0, "09:00开"),
        (120.0, 40.0, "06车13D号"),
        (160.0, 40.0, "二等座"),
        (20.0, 50.0, "票价:￥662.00"),
        (20.0, 60.0, "1101011990****0011"),
        (70.0, 60.0, "李四"),
        (20.0, 70.0, "电子客票号:0000000000000000000001"),
        (20.0, 80.0, "购买方名称:示例科技有限公司"),
        (110.0, 80.0, "统一社会信用代码:911101080000000194"),
    ]);
    let invoice = invoice_from_words(&page)?;
    assert_eq!((invoice.kind, invoice.total), (Kind::Rail, Some(66_200)));
    assert_eq!(invoice.buyer.tax_number, BUYER);
    let trip = invoice.trip.ok_or(Error::Damaged)?;
    assert_eq!(
        (trip.passenger.as_str(), trip.ticket.as_str()),
        ("李四", "0000000000000000000001")
    );
    let leg = trip.legs.first().ok_or(Error::Damaged)?;
    assert_eq!(
        (leg.from.as_str(), leg.to.as_str(), leg.number.as_str()),
        ("北京南", "上海虹桥", "G1")
    );
    assert_eq!(
        (leg.seat.as_str(), leg.class.as_str()),
        ("06车13D号", "二等座")
    );
    assert_eq!(
        (leg.date, leg.time),
        (Some(date(2025, 1, 6)), Some(time(9, 0, 0, 0)))
    );
    Ok(())
}

#[test]
fn words_that_are_no_invoice_are_refused() {
    assert_eq!(invoice_from_words(&[]), Err(Error::NotInvoice));
    assert_eq!(
        invoice_from_words(&words(&[(10.0, 10.0, "会议纪要")])),
        Err(Error::NotInvoice)
    );
    // Numbers that are none do no harm.
    let mut odd = words(NEW);
    for (i, word) in odd.iter_mut().enumerate() {
        word.left = [f64::NAN, f64::INFINITY, -1e300, 0.0]
            .get(i % 4)
            .copied()
            .unwrap_or(0.0);
        word.height = if i % 3 == 0 { f64::NAN } else { 0.0 };
    }
    let _ = invoice_from_words(&odd);
}

#[test]
fn small_shifts_and_pieces_change_nothing() -> Result<(), Error> {
    let whole = invoice_from_words(&words(NEW))?;
    // One party stands a little higher than the other.
    for (text, by) in [
        ("示例科技有限公司", 2.5),
        ("示例出行（上海）有限公司", -2.5),
    ] {
        let mut moved = words(NEW);
        let label = if by > 0.0 { 11.9 } else { 112.4 };
        for word in &mut moved {
            if word.text == text || word.text == "名称：" && (word.left - label).abs() < 0.1 {
                word.top += by;
            }
        }
        let invoice = invoice_from_words(&moved)?;
        assert_eq!(
            (&invoice.buyer, &invoice.seller),
            (&whole.buyer, &whole.seller),
            "{text}"
        );
    }
    // Every letter a word of its own, or numbers cut at the point.
    let pieces = |cut: fn(&str) -> Vec<String>| -> Vec<Word> {
        let mut out = Vec::new();
        for word in words(NEW) {
            let mut left = word.left;
            for text in cut(&word.text) {
                let width = text
                    .chars()
                    .map(|c| if c.is_ascii() { 1.6 } else { 3.2 })
                    .sum();
                out.push(Word {
                    text,
                    left,
                    width,
                    ..word.clone()
                });
                left += width;
            }
        }
        out
    };
    let letters = pieces(|t| t.chars().map(String::from).collect());
    let points = pieces(|t| t.split_inclusive('.').map(String::from).collect());
    for words in [letters, points] {
        let invoice = invoice_from_words(&words)?;
        assert_eq!(
            (invoice.net, invoice.tax, invoice.total),
            (whole.net, whole.tax, whole.total)
        );
        assert_eq!(
            invoice
                .lines
                .first()
                .map(|l| (l.amount, l.tax, l.rate.clone())),
            whole
                .lines
                .first()
                .map(|l| (l.amount, l.tax, l.rate.clone()))
        );
        assert_eq!(invoice.doubts(), []);
    }
    Ok(())
}

#[test]
fn several_in_one_pdf_are_refused() {
    let mut both = words(NEW);
    let next = words(NEW).into_iter().map(|w| Word { page: 1, ..w });
    both.extend(next);
    // The same one goes on.
    assert!(invoice_from_words(&both).is_ok());
    for word in both
        .iter_mut()
        .filter(|w| w.page == 1 && w.text == "25117000000000000017")
    {
        word.text = "25117000000000000018".into();
    }
    assert_eq!(invoice_from_words(&both), Err(Error::Several));
}

#[test]
fn the_one_taken_back_is_no_second_invoice() -> Result<(), Error> {
    let mut all: Vec<(f64, f64, &str)> = NEW.to_vec();
    all.push((11.5, 104.5, "被红冲蓝字数电发票号码:"));
    all.push((49.6, 104.5, "25117000000000000011"));
    let invoice = invoice_from_words(&words(&all))?;
    assert_eq!(invoice.number, "25117000000000000017");
    assert_eq!(invoice.replaces, "25117000000000000011");
    Ok(())
}

#[test]
fn a_sum_nothing_stands_behind_is_doubted() -> Result<(), Error> {
    let bare: Vec<Word> = words(NEW)
        .into_iter()
        .filter(|w| !w.text.contains('计') && !w.text.contains("¥90") && !w.text.contains("¥2"))
        .collect();
    let mut invoice = invoice_from_words(&bare)?;
    invoice.words.clear();
    (invoice.net, invoice.tax) = (None, None);
    assert!(invoice.doubts().contains(&Doubt::Missing("net")));
    Ok(())
}
