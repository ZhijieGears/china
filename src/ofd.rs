//! OFD, the Chinese page format: an archive of XML. An invoice in it stands as a file of its own, or only as words on its page with
//! marks that say which is which.

use std::collections::HashMap;

use flate2::{Decompress, FlushDecompress, Status};

use crate::error::Error;
use crate::invoice::{Invoice, Kind, Line, Rate, day, decimal, fen, kind_of_title, rate};
use crate::read::{is_invoice, read_xml};
use crate::words::{Word, invoice_from_words, tidy};
use crate::xml::walk;

/// More files than this has no invoice.
const FILES: usize = 10_000;

struct Entry {
    name: String,
    stored: bool,
    packed: usize,
    size: usize,
    header: usize,
}

/// An archive in memory.
struct Zip<'a> {
    file: &'a [u8],
    entries: Vec<Entry>,
    /// Bytes that may still be unpacked.
    left: usize,
}

fn u16_at(b: &[u8], at: usize) -> usize {
    let two = b.get(at..).and_then(|b| b.first_chunk());
    two.map_or(0, |b| usize::from(u16::from_le_bytes(*b)))
}

fn u32_at(b: &[u8], at: usize) -> usize {
    let four = b.get(at..).and_then(|b| b.first_chunk());
    four.map_or(0, |b| u32::from_le_bytes(*b) as usize)
}

impl<'a> Zip<'a> {
    fn open(file: &'a [u8], left: usize) -> Result<Self, Error> {
        let from = file.len().saturating_sub(22 + 0xFFFF);
        let tail = file.get(from..).unwrap_or_default();
        let at = tail.windows(4).rposition(|w| w == b"PK\x05\x06");
        let end = tail.get(at.ok_or(Error::Damaged)?..).unwrap_or_default();
        let count = u16_at(end, 10);
        if count > FILES {
            return Err(Error::TooLarge);
        }
        let mut rest = file.get(u32_at(end, 16)..).ok_or(Error::Damaged)?;
        let mut entries = Vec::with_capacity(count);
        for _ in 0..count {
            if !rest.starts_with(b"PK\x01\x02") {
                return Err(Error::Damaged);
            }
            let (name, method) = (u16_at(rest, 28), u16_at(rest, 10));
            let words = rest.get(46..46 + name).ok_or(Error::Damaged)?;
            // Encrypted, or packed in a way nobody uses here.
            if u16_at(rest, 8) & 1 != 0 || !matches!(method, 0 | 8) {
                return Err(Error::Damaged);
            }
            entries.push(Entry {
                name: key(&String::from_utf8_lossy(words)),
                stored: method == 0,
                packed: u32_at(rest, 20),
                size: u32_at(rest, 24),
                header: u32_at(rest, 42),
            });
            let next = 46 + name + u16_at(rest, 30) + u16_at(rest, 32);
            rest = rest.get(next..).ok_or(Error::Damaged)?;
        }
        Ok(Self {
            file,
            entries,
            left,
        })
    }

    fn get(&mut self, name: &str) -> Result<Option<Vec<u8>>, Error> {
        let name = key(name);
        let Some(entry) = self.entries.iter().find(|e| e.name == name) else {
            return Ok(None);
        };
        let head = self.file.get(entry.header..).unwrap_or_default();
        if !head.starts_with(b"PK\x03\x04") {
            return Err(Error::Damaged);
        }
        let from = 30 + u16_at(head, 26) + u16_at(head, 28);
        let packed = head
            .get(from..)
            .and_then(|b| b.get(..entry.packed))
            .ok_or(Error::Damaged)?;
        if entry.size > self.left {
            return Err(Error::TooLarge);
        }
        self.left -= entry.size;
        if entry.stored {
            return Ok(Some(packed.to_vec()));
        }
        // One byte more than it promises: what is longer is refused.
        let mut out = Vec::with_capacity(entry.size.min(packed.len().saturating_mul(1032)) + 1);
        let status =
            Decompress::new(false).decompress_vec(packed, &mut out, FlushDecompress::Finish);
        if !matches!(status, Ok(Status::StreamEnd)) || out.len() != entry.size {
            return Err(Error::Damaged);
        }
        Ok(Some(out))
    }
}

fn key(name: &str) -> String {
    let name = name.replace('\\', "/").to_ascii_lowercase();
    name.trim_start_matches('/').to_owned()
}

/// Where a file is that another one names: beside that one, or from the top if it begins with `/`.
fn beside(from: &str, name: &str) -> String {
    let mut path: Vec<&str> = match name.starts_with('/') {
        true => Vec::new(),
        false => from.split('/').collect(),
    };
    path.pop();
    for part in name.split('/') {
        match part {
            "" | "." => {}
            ".." => drop(path.pop()),
            _ => path.push(part),
        }
    }
    path.join("/")
}

pub(crate) fn read_ofd(file: &[u8], most: usize) -> Result<Invoice, Error> {
    let mut zip = Zip::open(file, most)?;
    let start = zip.get("OFD.xml")?.ok_or(Error::NotInvoice)?;
    let mut documents = Vec::new();
    let mut facts = HashMap::new();
    walk(&start, |node| {
        match node.name {
            "DocRoot" => documents.push(beside("OFD.xml", node.text)),
            "CustomData" => {
                let name = node.get("Name").unwrap_or_default().to_owned();
                facts.insert(name, node.text.to_owned());
            }
            _ => {}
        }
        Ok(())
    })?;
    let [document] = documents.as_slice() else {
        return Err(if documents.is_empty() {
            Error::Damaged
        } else {
            Error::Several
        });
    };
    // The file inside, wherever it is: programs do not agree on that.
    let names: Vec<String> = zip.entries.iter().map(|e| e.name.clone()).collect();
    let inside = |name: &&String| {
        name.ends_with(".xml")
            && (name.contains("attach") || name.ends_with("original_invoice.xml"))
    };
    let mut found = None;
    for name in names.iter().filter(inside) {
        let bytes = zip.get(name)?.unwrap_or_default();
        if is_invoice(&bytes) {
            let invoice = read_xml(&bytes)?;
            if found
                .as_ref()
                .is_some_and(|f: &Invoice| f.number != invoice.number)
            {
                return Err(Error::Several);
            }
            found = Some(invoice);
        }
    }
    if let Some(invoice) = found {
        return Ok(invoice);
    }
    from_pages(&mut zip, document, &facts)
}

/// A text on a page: its page and number, and its words.
type Texts = HashMap<(String, String), String>;

fn from_pages(
    zip: &mut Zip<'_>,
    document: &str,
    facts: &HashMap<String, String>,
) -> Result<Invoice, Error> {
    let file = zip.get(document)?.ok_or(Error::Damaged)?;
    let (mut pages, mut templates, mut tags) = (Vec::new(), HashMap::new(), None);
    walk(&file, |node| {
        let place = || beside(document, node.get("BaseLoc").unwrap_or_default());
        let id = || node.get("ID").unwrap_or_default().to_owned();
        match node.name {
            "Page" => pages.push((id(), place())),
            "TemplatePage" => drop(templates.insert(id(), place())),
            "CustomTags" => tags = Some(beside(document, node.text)),
            _ => {}
        }
        Ok(())
    })?;
    let (mut texts, mut words) = (Texts::new(), Vec::new());
    for (number, (id, place)) in pages.iter().enumerate() {
        let Some(file) = zip.get(place)? else {
            continue;
        };
        let mut under = Vec::new();
        page(
            &file,
            number,
            &mut words,
            |id_of, text| {
                texts.insert((id.clone(), id_of.to_owned()), text);
            },
            &mut under,
        )?;
        for template in under {
            let place = templates.get(&template);
            if let Some(file) = place.map(|p| zip.get(p)).transpose()?.flatten() {
                page(&file, number, &mut words, |_, _| {}, &mut Vec::new())?;
            }
        }
    }
    let marked = match tags {
        Some(tags) => marks(zip, &tags, &texts)?,
        None => Invoice::default(),
    };
    let fact = |name: &str| facts.get(name).cloned().unwrap_or_default();
    let mut out = match invoice_from_words(&words) {
        Ok(read) => read,
        Err(_) => Invoice {
            number: fact("发票号码"),
            code: fact("发票代码"),
            ..Invoice::default()
        },
    };
    // What is marked is sure; what was only seen fills the rest.
    let over = |to: &mut String, from: String| {
        if !from.is_empty() {
            *to = from;
        }
    };
    over(&mut out.number, fact("发票号码"));
    over(&mut out.number, marked.number);
    over(&mut out.code, marked.code);
    over(&mut out.check_code, marked.check_code);
    over(&mut out.buyer.tax_number, fact("购买方纳税人识别号"));
    over(&mut out.seller.tax_number, fact("销售方纳税人识别号"));
    for (to, from) in [
        (&mut out.buyer, marked.buyer),
        (&mut out.seller, marked.seller),
    ] {
        over(&mut to.name, from.name);
        over(&mut to.tax_number, from.tax_number);
        over(&mut to.address, from.address);
        over(&mut to.bank, from.bank);
    }
    over(&mut out.note, marked.note);
    over(&mut out.drawer, marked.drawer);
    over(&mut out.payee, marked.payee);
    over(&mut out.reviewer, marked.reviewer);
    out.date = marked.date.or_else(|| day(&fact("开票日期"))).or(out.date);
    out.net = marked.net.or_else(|| fen(&fact("合计金额"))).or(out.net);
    out.tax = marked.tax.or_else(|| fen(&fact("合计税额"))).or(out.tax);
    out.total = marked.total.or(out.total);
    if out.total.is_none() {
        out.total = out
            .net
            .zip(out.tax)
            .map(|(net, tax)| net.saturating_add(tax));
    }
    if !marked.lines.is_empty() {
        out.lines = marked.lines;
    }
    if out.kind == Kind::Unknown {
        let title: String = words.iter().map(|w| tidy(&w.text)).collect();
        out.kind = kind_of_title(&title);
    }
    out.red |= out.total.is_some_and(|t| t < 0);
    if out.number.is_empty() {
        return Err(Error::NotInvoice);
    }
    Ok(out)
}

/// The numbers in an attribute.
fn numbers(text: Option<&str>) -> Vec<f64> {
    let parts = text.unwrap_or_default().split_whitespace();
    parts.filter_map(|p| p.parse().ok()).collect()
}

/// Reads the texts of a page with where they stand.
fn page(
    file: &[u8],
    number: usize,
    words: &mut Vec<Word>,
    mut each: impl FnMut(&str, String),
    templates: &mut Vec<String>,
) -> Result<(), Error> {
    // The codes of a text end before the text does.
    let mut codes: Vec<(String, Vec<f64>, Option<String>)> = Vec::new();
    walk(file, |node| {
        match node.name {
            "Template" => templates.push(node.get("TemplateID").unwrap_or_default().to_owned()),
            "TextCode" => {
                let place =
                    ["X", "Y"].map(|n| numbers(node.get(n)).first().copied().unwrap_or(0.0));
                let deltas = node.get("DeltaX").map(str::to_owned);
                codes.push((node.text.to_owned(), place.to_vec(), deltas));
            }
            "TextObject" => {
                let id = node.get("ID").unwrap_or_default();
                each(id, codes.iter().map(|c| c.0.as_str()).collect());
                let bounds = numbers(node.get("Boundary"));
                let [left, top, ..] = bounds.as_slice() else {
                    codes.clear();
                    return Ok(());
                };
                let size = numbers(node.get("Size")).first().copied().unwrap_or(3.0);
                let turn = numbers(node.get("CTM"));
                let (a, b, c, d, e, f) = match turn.as_slice() {
                    [a, b, c, d, e, f] => (*a, *b, *c, *d, *e, *f),
                    _ => (1.0, 0.0, 0.0, 1.0, 0.0, 0.0),
                };
                for (text, place, deltas) in codes.drain(..) {
                    let [x, y] = place.as_slice() else { continue };
                    let steps = deltas.as_deref().map(steps).unwrap_or_default();
                    // Where nothing is said each letter is as wide as it is by nature.
                    let own = |c: char| if c.is_ascii() { size * 0.5 } else { size };
                    let mut wide = 0.0;
                    let mut letters = text.chars().enumerate().peekable();
                    while let Some((i, c)) = letters.next() {
                        let step = steps.get(i).copied().filter(|_| letters.peek().is_some());
                        wide += step.unwrap_or_else(|| own(c));
                    }
                    let height = size * d.abs().max(b.abs());
                    words.push(Word {
                        page: number,
                        left: left + a * x + c * y + e,
                        top: top + b * x + d * y + f - height * 0.88,
                        width: wide * a.abs().max(c.abs()),
                        height,
                        text,
                    });
                }
            }
            _ => {}
        }
        Ok(())
    })
}

/// How far each letter is from the one before: `g 4 1.5 3` is four times 1.5 and then 3.
fn steps(text: &str) -> Vec<f64> {
    let mut out = Vec::new();
    let mut parts = text.split_whitespace();
    while let Some(part) = parts.next() {
        if part == "g" {
            let times: usize = parts.next().and_then(|n| n.parse().ok()).unwrap_or(0);
            let step = parts.next().and_then(|n| n.parse().ok()).unwrap_or(0.0);
            // No line has more letters.
            out.extend(std::iter::repeat_n(step, times.min(1_000)));
        } else {
            out.push(part.parse().unwrap_or(0.0));
        }
        if out.len() > 10_000 {
            break;
        }
    }
    out
}

/// What the marks say: each one names the texts that are its value.
fn marks(zip: &mut Zip<'_>, list: &str, texts: &Texts) -> Result<Invoice, Error> {
    let mut out = Invoice::default();
    let Some(file) = zip.get(list)? else {
        return Ok(out);
    };
    let mut files = Vec::new();
    walk(&file, |node| {
        if node.name == "FileLoc" {
            files.push(beside(list, node.text));
        }
        Ok(())
    })?;
    for name in files {
        let Some(file) = zip.get(&name)? else {
            continue;
        };
        let mut value = String::new();
        walk(&file, |node| {
            if node.name == "ObjectRef" {
                let page = node.get("PageRef").unwrap_or_default().to_owned();
                if let Some(text) = texts.get(&(page, node.text.to_owned())) {
                    value.push_str(text);
                }
                return Ok(());
            }
            let text = std::mem::take(&mut value);
            mark(&mut out, node.name, text.trim());
            Ok(())
        })?;
    }
    Ok(out)
}

fn mark(out: &mut Invoice, name: &str, text: &str) {
    if text.is_empty() {
        return;
    }
    if name == "Item" {
        out.lines.push(Line {
            name: text.to_owned(),
            ..Line::default()
        });
        return;
    }
    if let Some(line) = out.lines.last_mut() {
        match name {
            "Specification" => return text.clone_into(&mut line.spec),
            "MeasurementDimension" => return text.clone_into(&mut line.unit),
            "Quantity" => return line.quantity = decimal(text).unwrap_or_default(),
            "Price" => return line.price = decimal(text).unwrap_or_default(),
            "Amount" => return line.amount = fen(text),
            "TaxAmount" => return line.tax = fen(text),
            "TaxScheme" => return line.rate = rate(text).or(Some(Rate::Other(text.to_owned()))),
            _ => {}
        }
    }
    let to = match name {
        "InvoiceNo" => &mut out.number,
        "InvoiceCode" => &mut out.code,
        "InvoiceCheckCode" => &mut out.check_code,
        "BuyerName" => &mut out.buyer.name,
        "BuyerTaxID" => &mut out.buyer.tax_number,
        "BuyerAddrTel" => &mut out.buyer.address,
        "BuyerFinancialAccount" => &mut out.buyer.bank,
        "SellerName" => &mut out.seller.name,
        "SellerTaxID" => &mut out.seller.tax_number,
        "SellerAddrTel" => &mut out.seller.address,
        "SellerFinancialAccount" => &mut out.seller.bank,
        "Note" => &mut out.note,
        "InvoiceClerk" => &mut out.drawer,
        "Payee" => &mut out.payee,
        "Checker" => &mut out.reviewer,
        "IssueDate" => return out.date = day(text),
        "TaxExclusiveTotalAmount" => return out.net = fen(text),
        "TaxTotalAmount" => return out.tax = fen(text),
        "TaxInclusiveTotalAmount" => return out.total = fen(text),
        _ => return,
    };
    // Some stand there twice.
    if to.is_empty() {
        text.clone_into(to);
    }
}
