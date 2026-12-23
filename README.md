# china

What only China has: numbers of people, companies, phones and cars; amounts in words; and invoices (发票, *fapiao*), which it reads from their files, has checked by the tax office and has issued. A Rust library.

| Feature | What for |
|---|---|
| always there | `id_card`, `credit_code`, `organisation_code`, `tax_number`, `mobile`, `plate`, `in_words`, `of_words` |
| `invoice` | reads an invoice from XML, XBRL, OFD, the words of a PDF or the text of its QR code; says what does not fit in it; reckons its tax |
| `aliyun`, `tencent` | has an invoice checked by the tax office (发票查验), through Alibaba Cloud or Tencent Cloud; with `invoice` |
| `baiwang` | has invoices issued and taken back (开票, 红冲) through 百旺金穗云; with `invoice` |

It sends nothing itself. For every matter with a provider there are two functions: one makes the request, which your program sends; the other says what the answer means. It has no network, no clock, no chance, no threads and no state, and logs nothing.

It does not: say whether a person or a company exists or belongs to a name; know the names of the places in a number, public holidays, the lunar calendar or tax rates; read invoices from pictures or draw them; sign in at the tax office; claim tax back (勾选抵扣); check the signature in a file; or take payments and send messages.

## Use

```toml
[dependencies]
china = { git = "https://github.com/ZhijieGears/china", tag = "v0.1.1", features = ["invoice", "tencent"] }
http = "1.6"
jiff = "1.1"
```

No feature is on by itself. `jiff` is in the types you exchange with it, `http` with the providers. There is no `unsafe` code in it.

### Numbers

```rust
use china::{Error, Holder, PlateKind, TaxNumber};

let card = china::id_card("11010519491231002X")?;
assert_eq!((card.region.as_str(), card.female, card.holder), ("110105", true, Holder::Citizen));
assert_eq!(card.born, jiff::civil::date(1949, 12, 31));
assert_eq!(china::id_card("110105194912310021"), Err(Error::BadCheck));

let company = china::credit_code("91350100M000100Y43")?;
assert_eq!((company.organisation.as_str(), company.business), ("M000100Y4", true));
assert!(matches!(china::tax_number("91350100M000100Y43")?, TaxNumber::Company(_)));

assert_eq!(china::mobile("+86 138-0013-8000")?, "13800138000");
assert_eq!(china::plate("京 A·D12345")?.kind, PlateKind::Electric);
# Ok::<(), Error>(())
```

Spaces, wide letters and small ones are taken and put right: store what comes back (`number`), not what somebody typed. An identity card of 15 digits comes back as the one of 18 that took its place. A right check digit means that nobody mistyped it, no more. There is no clock in here, so compare `born` with today. For a company take only `TaxNumber::Company`: `Other` may be a mistyped one.

### Amounts in words

```rust
assert_eq!(china::in_words(10_700_053), "壹拾万柒仟圆伍角叁分"); // fen
assert_eq!(china::of_words("人民币壹拾万零柒仟元伍角叁分")?, 10_700_053);
# Ok::<(), china::Error>(())
```

All amounts here are `i64` in fen: 100 of them are 1 yuan.

### Read an invoice

| What somebody hands in | How to read it |
|---|---|
| `.xml` (数电发票), `.ofd`, `.xbrl` or `.xml` of a ticket | `read_invoice(&bytes, most)` |
| `.pdf` | if a file is attached to it, that file with `read_invoice`; else its words with `invoice_from_words` |
| a photograph | the QR code, read by something else, with `invoice_from_code`: only number, day, one amount, and the check code of an older one. Enough to have it checked, which brings the rest |

```rust
use china::{Doubt, Error, Kind, Rate, read_invoice};

let file = r#"<EInvoice><Header><EIid>25117000000000000017</EIid>
  <InherentLabel><GeneralOrSpecialVAT><LabelCode>02</LabelCode></GeneralOrSpecialVAT></InherentLabel></Header>
<EInvoiceData>
  <SellerInformation><SellerIdNum>91350100M000100Y43</SellerIdNum><SellerName>示例餐饮有限公司</SellerName></SellerInformation>
  <BuyerInformation><BuyerName>示例科技有限公司</BuyerName></BuyerInformation>
  <BasicInformation><TotalAmWithoutTax>283.02</TotalAmWithoutTax><TotalTaxAm>16.98</TotalTaxAm>
    <TotalTax-includedAmount>300.00</TotalTax-includedAmount></BasicInformation>
  <IssuItemInformation><ItemName>*餐饮服务*餐费</ItemName><Amount>283.02</Amount><TaxRate>0.06</TaxRate><ComTaxAm>16.98</ComTaxAm></IssuItemInformation>
</EInvoiceData>
<TaxSupervisionInfo><IssueTime>2025-03-05 10:11:12</IssueTime></TaxSupervisionInfo></EInvoice>"#;

let mut invoice = read_invoice(file.as_bytes(), 20 << 20)?; // at most 20 MiB, unpacked
assert_eq!((invoice.kind, invoice.total), (Kind::Ordinary, Some(30_000)));
assert_eq!(invoice.lines[0].rate, Some(Rate::Percent("6".into())));
assert!(invoice.doubts().is_empty());

invoice.total = Some(40_000);
assert_eq!(invoice.doubts(), [Doubt::Total]);
# Ok::<(), Error>(())
```

**Everybody can make such a file.** `doubts` finds what is missing and what does not add up; none of them does not mean that the amounts are right, and whether an invoice is genuine only the tax office knows: have it checked. What a QR code gives is always in doubt, as the names are not in it. An invoice is paid once: keep `code` and `number` of every one you took, and refuse the same again.

From a PDF you need its words and where they stand, in millimetres from the upper left corner, each page from 0. Leave out words that are turned or cannot be seen: they are stamps and watermarks. A word may be anything from a letter to a row of a box, but not two columns in one.

```rust
use china::{Word, invoice_from_words};

# fn words_of_the_pdf() -> Vec<(usize, String, f64, f64, f64, f64)> { vec![(0, "发票号码：25117000000000000017".into(), 150.0, 10.0, 45.0, 3.0)] }
let words: Vec<Word> = words_of_the_pdf()
    .into_iter()
    .map(|(page, text, left, top, width, height)| Word { page, text, left, top, width, height })
    .collect();
let invoice = invoice_from_words(&words)?;
assert_eq!(invoice.number, "25117000000000000017");
# Ok::<(), china::Error>(())
```

What stands on a page is laid out differently by every program: show somebody what was read if `doubts` finds anything. A scanned page has no words (`not_invoice`); a PDF with several invoices is refused (`several`): give the pages of one alone.

### Have it checked

```rust
use china::{Answer, Call, Checker, State, Tencent, TencentKeys, Why, invoice_from_code};

# fn main() -> Result<(), china::Error> {
// Once, and kept: it may be shared by all threads. `Aliyun` is used in the same way.
let tencent = Tencent::new(&TencentKeys { id: "AKIDexample".into(), secret: "secret".into() })?;

let given = invoice_from_code("01,32,,25117000000000000017,113.5,20250305,,A1B2")?;
let call = Call {
    now: "2025-03-06T01:02:03Z".parse().unwrap(), // the real time
    random: "f81d4fae7dec11d0a76500a0".into(),    // new ones every time
};
let request = tencent.check(&given, &call)?;
assert_eq!(request.method(), "POST");

// Your program sends it; this is what came back.
let answer = http::Response::new(br#"{"Response":{"RequestId":"r1","Invoice":{"Number":"25117000000000000017",
    "Date":"20250305","Type":"0910","IsAbandoned":"N","AmountWithTax":"113.50"}}}"#.to_vec());
match tencent.checked(&answer) {
    Answer::Done(checked) => {
        assert_eq!(checked.state, State::Valid);
        // The tax office has one like this. Is it the one you were given?
        assert!(given.differs(&checked.invoice).is_empty());
    }
    Answer::Refused(Why::NotFound | Why::Differs, _) => println!("not genuine, or read wrongly"),
    Answer::Refused(why, said) => println!("{}: {}", why.code(), said.text),
    Answer::Unknown(said) => println!("ask again later: {}", said.text),
}
# Ok(())
# }
```

- It needs the number, the day, the code of an older one, and an amount: with tax for one with 20 digits and for used cars, without for the others. An older 普通发票 needs its check code instead. All of it is in what was read. What is missing is said by `bad_field`, before a question is paid for.
- The tax office answers from the day after an invoice was issued (`too_new`), for five years, and **five times a day for one invoice**: store what you were told.
- Every question costs money, `not_found` and `differs`, too.
- `Invoice::differs(&other)` says what is not the same, of all that both have: `kind`, `number`, `code`, `buyer`, `buyer_number`, `seller`, `seller_number`, `net`, `tax`, `total`, `date`. A digit hidden as `*` fits any.
- An invoice can be taken back later: ask again before you pay for something large.

### Issue one

```rust
use china::{Answer, Baiwang, BaiwangKeys, Call, Invoice, Kind, Line, Order, Party, Progress, Rate};

# fn main() -> Result<(), china::Error> {
let baiwang = Baiwang::new(&BaiwangKeys {
    id: "key".into(),
    secret: "secret".into(),
    company: "1600000000000000002".into(), // see `company`
    login: "13800138000".into(),
    address: String::new(), // their cloud
})?;

let mut invoice = Invoice {
    kind: Kind::Special,
    seller: Party { name: "示例商贸有限公司".into(), tax_number: "91350100M000100Y43".into(), ..Party::default() },
    buyer: Party { name: "示例科技有限公司".into(), tax_number: "91350100M000100Y43".into(), ..Party::default() },
    lines: vec![Line {
        name: "笔记本".into(),
        quantity: "2".into(),
        price: "5000".into(),       // without tax
        amount: Some(1_000_000),    // without tax, in fen
        rate: Some(Rate::Percent("13".into())),
        tax_code: "1090511010000000000".into(), // 税收分类编码
        ..Line::default()
    }],
    drawer: "张三".into(),
    ..Invoice::default()
};
invoice.add_up()?; // the tax of the lines, and the sums
assert_eq!(invoice.total, Some(1_130_000));

let call = Call { now: "2025-03-06T01:02:03Z".parse().unwrap(), random: "f81d4fae7dec11d0a76500a0".into() };
let order = Order { number: "F-2025-17".into(), invoice, email: "ada@example.com".into(), ..Order::default() };
let request = baiwang.issue(&order, &call)?;
// Send it, then: baiwang.taken(&answer). It takes a while; some seconds later:
let request = baiwang.look("F-2025-17", &call)?;
let answer = http::Response::new(r#"{"code":"0","data":{"fpxx":{"status":"2","qdfphm":"25317000000000000009",
    "kprq":"20250306090203","jshj":"11300.00","pdf":"https://example.com/a.pdf"}}}"#.as_bytes().to_vec());
match baiwang.looked(&answer) {
    Answer::Done(Progress::Issued(done)) => {
        assert_eq!(done.invoice.number, "25317000000000000009");
        println!("{} at {:?}", done.pdf, done.at); // keep both
    }
    Answer::Done(progress) => println!("{progress:?}"),
    Answer::Refused(why, said) => println!("{}: {}", why.code(), said.text),
    Answer::Unknown(said) => println!("ask again later: {}", said.text),
}
# Ok(())
# }
```

- **One order, one number, for ever.** After `Unknown`, or if no answer came at all, look first; then send it again under the same number: 百旺 knows it by that. Under another number a second invoice is issued. What `look` answers for an order that never arrived is not documented: a `Refused` or an `Unknown` there is no reason for another number either, send the same again. A `Failed` one is put right and sent under the same number, too.
- Prices with tax: `split_tax(total, &rate)` gives the amount without and the tax. Put both into the line and leave `price` empty: it is reckoned from `quantity`. A price you give has to fit the amount, with at most ten places; `add_up` keeps a tax that is there.
- A discount is a line below zero right after the line it is for, with the same `name`, `tax_code` and `rate`. All must add up: what does not is a `bad_line` with the line, or a `bad_field` named as the doubt.
- `looked` gives one `Progress` at a time: ask again after `Working`, some minutes apart, and after each step below.
- `Progress::Face`: the one who issues has to show their face, now and then. Send `face(number, seller's tax number, &call)`, show what `faced(&answer)` gives as a QR code; they scan it with the app of the tax office. `Progress::Login`: they have to sign in on the pages of 百旺.
- 百旺 can call an address of yours when something happened. `baiwang_told(&body)` gives the number of the order; look then, as nobody signs the call. (The body is JSON in Base64, as they send it.) Answer with `BAIWANG_TOLD`.

To take one back, all of it or a part:

```rust
use china::{Because, Invoice, Part, Reversal};

# fn back(baiwang: &china::Baiwang, original: Invoice, call: &china::Call) -> Result<(), china::Error> {
let reversal = Reversal {
    number: "F-2025-17-back".into(), // a new number, of its own
    original,                        // as it was issued, with its lines and its number
    at: jiff::civil::datetime(2025, 3, 6, 9, 2, 3, 0), // `Issued::at`
    because: Because::Returned,
    parts: vec![Part { line: 0, amount: 500_000, tax: 65_000 }], // empty for all of it; the tax is its share
    drawer: "张三".into(),
};
let request = baiwang.take_back(&reversal, call)?; // answer: `taken`
let request = baiwang.look_back("F-2025-17-back", call)?; // answer: `looked_back`
# Ok(())
# }
```

If the buyer has used the invoice already, they have to agree within 72 hours (`Progress::Agreement`): ask again now and then.

## All there is

Everything is `Clone`, `Debug` and `PartialEq` unless said; enums without anything in them are `Copy`. Texts that are not known are empty, amounts `None`.

| Function | |
|---|---|
| `id_card(&str) -> Result<IdCard, Error>` | `IdCard { number, holder: Holder, region, born: Date, female: bool }` |
| `credit_code(&str) -> Result<CreditCode, Error>` | `CreditCode { number, region, organisation, business: bool }`; `business` is false for authorities, associations and the like |
| `organisation_code(&str) -> Result<String, Error>` | the older 组织机构代码, nine letters and digits, without `-` |
| `tax_number(&str) -> Result<TaxNumber, Error>` | `TaxNumber`: `Company(CreditCode)`, `Person(IdCard)`, `Other(String)` (15 to 20 letters and digits nothing can check) |
| `mobile(&str) -> Result<String, Error>` | eleven digits |
| `plate(&str) -> Result<Plate, Error>` | `Plate { number, kind: PlateKind }` |
| `in_words(i64) -> String`, `of_words(&str) -> Result<i64, Error>` | below zero with `负` in front |
| `read_invoice(&[u8], usize) -> Result<Invoice, Error>`, `invoice_from_words(&[Word])`, `invoice_from_code(&str)` | |
| `split_tax(i64, &Rate) -> Option<(i64, i64)>` | without tax, and the tax; `None` for a rate that cannot be |
| `Invoice::doubts(&self) -> Vec<Doubt>`, `Invoice::differs(&self, &Invoice) -> Vec<&'static str>` | |
| `Invoice::add_up(&mut self) -> Result<(), Error>` | puts in what is missing of the tax of the lines, then `net`, `tax`, `total`, `words`, `red` |
| `Aliyun::new(&AliyunKeys)`, `Tencent::new(&TencentKeys)` | keys are `{ id, secret }`, of a user who may do nothing else |
| `trait Checker` | `check(&Invoice, &Call) -> Result<Request<Vec<u8>>, Error>`, `checked(&Response<Vec<u8>>) -> Answer<Checked>` |
| `Baiwang::new(&BaiwangKeys)` | |
| `Baiwang::company(name, tax number, &Call)`, `found(&Response) -> Answer<String>` | `BaiwangKeys::company`, asked for once |
| `Baiwang::issue(&Order, &Call)`, `take_back(&Reversal, &Call)`, `taken(&Response) -> Answer<()>` | `Done` says that it was taken, no more |
| `Baiwang::look(number, &Call)`, `looked`; `look_back(number, &Call)`, `looked_back` | `Answer<Progress>` |
| `Baiwang::face(number, tax number, &Call)`, `faced(&Response) -> Answer<String>` | |
| `baiwang_told(&[u8]) -> Result<String, Error>`, `BAIWANG_TOLD: &str` | answer with `content-type: application/json` |

| Type | |
|---|---|
| `Holder` | `Citizen`, `HongKong`, `Macau`, `Taiwan`, `Foreigner` |
| `PlateKind` | `Ordinary`, `Electric`, `Special`, `Diplomat` |
| `Invoice`, `Default` | `kind: Kind`, `code`, `number`, `date: Option<Date>`, `red: bool` (takes another one back), `replaces` (that one's number), `check_code`, `seller: Party`, `buyer: Party`, `net`, `tax`, `total: Option<i64>`, `words`, `lines: Vec<Line>`, `note`, `drawer`, `payee`, `reviewer`, `trip: Option<Trip>`, `more: Vec<(String, String)>` (what special trades have, by the names in the file or on the page) |
| `Kind`, `Default` | `Special` (专用), `Ordinary` (普通), `Toll`, `Rail`, `Air`, `Vehicle`, `UsedVehicle`, `Unknown` |
| `Party`, `Default` | `name`, `tax_number`, `address`, `phone`, `bank`, `account`; on older ones the phone stands behind the address and the account behind the bank |
| `Line`, `Default` | `name`, `spec`, `unit`, `quantity`, `price` (decimal texts), `amount: Option<i64>`, `rate: Option<Rate>`, `tax: Option<i64>`, `tax_code` |
| `Rate` | `Percent(String)` (`13`, `1.5`; not `0.13`: only 0 and 0.5 to 20 can be reckoned with), `Exempt` (免税), `Untaxed` (不征税), `Other(String)` |
| `Trip`, `Default` | `passenger`, `id`, `ticket`, `legs: Vec<Leg>`, `fare`, `fuel`, `fund`, `refunded: Option<i64>`, `remark` |
| `Leg`, `Default` | `from`, `to`, `number`, `carrier`, `date: Option<Date>`, `time: Option<Time>`, `seat`, `class` |
| `Doubt`, `Copy` | `Missing(&'static str)` (`number`, `date`, `total`, `buyer`, `seller`, `net`; an order not issued yet has no `number` and `date`), `Number`, `Buyer`, `Seller` (tax numbers), `Net`, `Tax`, `Total`, `Words`, `LineTax(usize)`, `LineAmount(usize)`; `code()` gives `missing`, `number`, ..., `line_tax`, `line_amount` |
| `Word`, `Default` | `page: usize`, `text: String`, `left`, `top`, `width`, `height: f64` |
| `Call` | `now: Timestamp`, `random: String` (16 to 32 letters and digits) |
| `Checked` | `invoice: Invoice`, `state: State` |
| `State` | `Valid`, `Cancelled` (作废), `Reversed` (红冲), `PartlyReversed` |
| `BaiwangKeys`, `Default`, not `Debug` and not `PartialEq`; so are the other keys | `id`, `secret`, `company`, `login` (the name at 电子税务局, mostly a mobile number), `address` |
| `Order`, `Default` | `number` (1 to 40 letters, digits, `-`, `_`), `invoice` (`Special` or `Ordinary`), `person: bool` (the buyer is no company), `email` (several with `,` between), `phone` (as `mobile` gives it), `reason: u8` (0; 1 to 3 for a small business that pays 3% or 1% although it could be free: 1 the duty arose before April 2022, 2 it corrects an earlier one, 3 it gives up being free), `extra` (a `String` with a JSON object: further fields in the words of 百旺, for special trades) |
| `Reversal` | `number`, `original: Invoice`, `at: DateTime`, `because: Because`, `parts: Vec<Part>`, `drawer` |
| `Because` | `Mistake` (all of it only), `Returned`, `Stopped`, `Allowance` |
| `Part`, `Copy` | `line: usize` (from 0, not a discount: it is in the line before it), `amount: i64` above zero, `tax: i64`: its share of the tax of the line, 0 if there is none |
| `Progress` | `Working`, `Login`, `Face`, `Agreement`, `Issued(Box<Issued>)`, `Cancelled(String)`, `Failed(String)` |
| `Issued` | `invoice`, `at: Option<DateTime>`, `pdf`, `ofd`, `xml`, `page`: addresses, empty until they are ready |
| `Answer<T>` | `Done(T)`, `Refused(Why, Said)`, `Unknown(Said)` |
| `Said` | `code`, `text`, `trace`: the provider's own words, for those who look after the system |

The things made by `new` are not `Clone`: share them in an `Arc`. They show no secrets.

`Why` is `Copy`; `why.code()` is its name:

| Code | Meaning | What to do |
|---|---|---|
| `not_found` | the tax office has no such invoice | not genuine, or read wrongly |
| `differs` | there is one with this number, but another day, amount or check code | the same |
| `too_new` | it is of today | ask tomorrow |
| `too_old` | older than five years | somebody has to look at it |
| `often` | five times today, or too many requests | tomorrow; later |
| `funds` | nothing left at the provider | pay; tell somebody |
| `rights` | keys, rights, or somebody has to sign in | nothing works until it is put right; tell somebody |
| `wrong` | anything else | see `Said` |

`Error` is `Copy`; `error.code()` is its name, and `to_string()` adds the field:

| Code | Meaning |
|---|---|
| `bad_length`, `bad_character`, `bad_check`, `bad_region`, `bad_date` | what is wrong in a number; `bad_check`: mistyped |
| `bad_words` | no amount in words |
| `not_invoice` | no invoice, or nothing in it can be read, as in a scanned page |
| `several` | more than one invoice in a file |
| `damaged` | it cannot be read, or an amount or a day in it is none |
| `too_large` | larger than you allow, or sums nobody can have |
| `bad_key` | a key that cannot be right: which |
| `bad_field` | something in what you gave that is missing or cannot be so: which |
| `bad_line` | the same in a line: `BadLine(usize, &'static str)`, which line, from 0, and which field; `discount`: it does not stand behind what it is for |

## Limits

`read_invoice` takes what you allow, before and after unpacking; 20 MiB is plenty. An invoice may have 2,000 lines to be issued. The rest is as large as what you give it: limit it before.

| On a laptop | Time | Memory besides the file |
|---|---|---|
| XML, one line | 7 µs | 1 KB |
| XML, 2,000 lines | 3.4 ms | 0.7 MB |
| OFD, 46 KB | 0.3 ms | 80 KB |
| words of a page, 20 lines | 0.15 ms | 30 KB |
| a number checked | under 1 µs | none |

Time and memory grow with the input. No cache is needed; what a provider told you about an invoice you store.

## Made with

`quick-xml` for XML, `flate2` with `zlib-rs` to unpack, `http`, `serde_json`, `aws-lc-rs` for signatures, `base64`, `jiff`. The archive of an OFD file is read by some lines of its own: the libraries for that do much more than is needed here. The SDKs of the providers bring their own network clients.

## Tested

Reading: with 55 public samples of invoices, some of them made up by others, in all formats, and with broken ones. The pages of rail tickets (`invoice_from_words`) only with one made up here. Signatures: against ones made by a second program after the documents. The providers: with answers as they are documented, **not yet with a real account of any of them**.

Apache-2.0.
