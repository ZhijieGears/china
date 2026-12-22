//! An invoice read from the words on its page and where they stand: for a PDF without a file inside.

use crate::error::Error;
use crate::invoice::{
    Invoice, Kind, Leg, Line, Trip, day, decimal, fen, kind_of_number, kind_of_title, rate,
};
use crate::money::of_words;
use crate::read::time;

/// A word on a page, in millimetres from the upper left corner.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Word {
    /// The page, from 0.
    pub page: usize,
    /// What it says.
    pub text: String,
    /// How far from the left.
    pub left: f64,
    /// How far from the top.
    pub top: f64,
    /// How wide.
    pub width: f64,
    /// How high.
    pub height: f64,
}

/// The radicals some fonts have in place of the characters that look like them, from U+2F00 on.
const RADICALS: &str = "一丨丶丿乙亅二亠人儿入八冂冖冫几凵刀力勹匕匚匸十卜卩厂厶又口囗土士夂夊夕大女子宀寸小尢尸屮山巛工己巾干幺广廴廾弋弓彐彡彳心戈戶手支攴文斗斤方无日曰月木欠止歹殳毋比毛氏气水火爪父爻爿片牙牛犬玄玉瓜瓦甘生用田疋疒癶白皮皿目矛矢石示禸禾穴立竹米糸缶网羊羽老而耒耳聿肉臣自至臼舌舛舟艮色艸虍虫血行衣襾見角言谷豆豕豸貝赤走足身車辛辰辵邑酉釆里金長門阜隶隹雨靑非面革韋韭音頁風飛食首香馬骨高髟鬥鬯鬲鬼魚鳥鹵鹿麥麻黃黍黑黹黽鼎鼓鼠鼻齊齒龍龜龠";

/// Without spaces, with the narrow forms of signs, letters and digits.
pub(crate) fn tidy(text: &str) -> String {
    let one = |c: char| match c {
        '￥' => '¥',
        '\u{FF01}'..='\u{FF5E}' => char::from_u32(u32::from(c) - 0xFEE0).unwrap_or(c),
        '\u{2F00}'..='\u{2FD5}' => {
            let place = u32::from(c) - 0x2F00;
            RADICALS.chars().nth(place as usize).unwrap_or(c)
        }
        _ => c,
    };
    text.chars()
        .filter(|c| {
            !c.is_whitespace() && !matches!(c, '\u{200B}'..='\u{200F}' | '\u{FEFF}' | '\u{FFFD}')
        })
        .map(one)
        .collect()
}

/// A word made tidy; `y` goes on from page to page.
#[derive(Clone, Debug)]
struct Bit {
    text: String,
    left: f64,
    right: f64,
    y: f64,
    height: f64,
}

/// What stands on one line, from left to right.
#[derive(Debug, Default)]
struct Row {
    bits: Vec<Bit>,
    y: f64,
}

/// A label found in a row: which of its bits it begins and ends in, and what stands behind it in the last one.
struct Label {
    first: usize,
    last: usize,
    left: f64,
    right: f64,
    rest: String,
}

impl Row {
    fn text(&self) -> String {
        self.bits.iter().map(|b| b.text.as_str()).collect()
    }

    /// Where a text stands, even if its letters are words of their own: the first place from bit `from` on.
    fn find(&self, label: &str, from: usize) -> Option<Label> {
        for (first, bit) in self.bits.iter().enumerate().skip(from) {
            // It may begin inside of a word only where that word holds all of it.
            if let Some(at) = bit.text.find(label) {
                let rest = bit.text.get(at + label.len()..).unwrap_or_default();
                let letters = bit.text.chars().count().max(1) as f64;
                let step = (bit.right - bit.left) / letters;
                let before = bit.text.get(..at).unwrap_or_default().chars().count() as f64;
                let left = bit.left + step * before;
                return Some(Label {
                    first,
                    last: first,
                    left,
                    right: left + step * label.chars().count() as f64,
                    rest: rest.to_owned(),
                });
            }
            let mut want = label;
            for (last, bit) in self.bits.iter().enumerate().skip(first) {
                if let Some(rest) = bit.text.strip_prefix(want) {
                    return Some(Label {
                        first,
                        last,
                        left: self.bits.get(first).map_or(0.0, |b| b.left),
                        right: bit.right,
                        rest: rest.to_owned(),
                    });
                }
                match want.strip_prefix(bit.text.as_str()) {
                    Some(more) if !bit.text.is_empty() => want = more,
                    _ => break,
                }
            }
        }
        None
    }
}

/// Labels a value ends at.
const LABELS: [&str; 21] = [
    "名称:",
    "识别号:",
    "统一社会信用代码",
    "纳税人",
    "地址、电话:",
    "地址电话:",
    "地址:",
    "开户行",
    "电话:",
    "发票代码:",
    "发票号码:",
    "开票日期:",
    "校验码:",
    "机器编号:",
    "收款人:",
    "复核",
    "开票人:",
    "销售方:",
    "密码区",
    "(小写)",
    "共1页",
];

/// Letters that stand beside the boxes, one under the other or in one word.
fn beside(text: &str) -> bool {
    matches!(
        text,
        "购" | "买"
            | "方"
            | "信"
            | "息"
            | "销"
            | "售"
            | "密"
            | "码"
            | "区"
            | "备"
            | "注"
            | "购买方信息"
            | "销售方信息"
            | "购买方"
            | "销售方"
            | "备注"
    )
}

struct Page {
    rows: Vec<Row>,
}

impl Page {
    fn new(words: &[Word]) -> Self {
        let mut bits: Vec<Bit> = words
            .iter()
            .filter(|w| w.left.is_finite() && w.top.is_finite() && w.height > 0.0)
            .map(|w| Bit {
                text: tidy(&w.text),
                left: w.left,
                right: w.left + w.width.max(0.1),
                y: w.page as f64 * 2_000.0 + w.top + w.height / 2.0,
                height: w.height.min(20.0),
            })
            .filter(|b| !b.text.is_empty())
            .collect();
        // The letters beside the boxes stand between the rows: they come last, and make none where there is one.
        bits.sort_by(|a, b| {
            beside(&a.text)
                .cmp(&beside(&b.text))
                .then(a.y.total_cmp(&b.y))
        });
        let mut rows: Vec<Row> = Vec::new();
        for bit in bits {
            let near = bit.height.min(3.6) * 0.45;
            let row = if beside(&bit.text) {
                let far = |r: &&mut Row| (r.y - bit.y).abs();
                rows.iter_mut().min_by(|a, b| far(a).total_cmp(&far(b)))
            } else {
                rows.last_mut()
            };
            match row {
                Some(row) if (bit.y - row.y).abs() < near => row.bits.push(bit),
                _ => rows.push(Row {
                    y: bit.y,
                    bits: vec![bit],
                }),
            }
        }
        rows.sort_by(|a, b| a.y.total_cmp(&b.y));
        for row in &mut rows {
            row.bits.sort_by(|a, b| a.left.total_cmp(&b.left));
            let bits = std::mem::take(&mut row.bits);
            for bit in bits {
                match row.bits.last_mut().filter(|last| one_number(last, &bit)) {
                    Some(last) => {
                        last.text.push_str(&bit.text);
                        last.right = bit.right;
                    }
                    None => row.bits.push(bit),
                }
            }
        }
        Self { rows }
    }

    /// The first row with a label, from row `from` on.
    fn find(&self, label: &str, from: usize) -> Option<(usize, Label)> {
        let rows = self.rows.iter().enumerate().skip(from);
        rows.filter_map(|(i, row)| Some((i, row.find(label, 0)?)))
            .next()
    }

    /// What stands behind a label on its row: up to the next label, or to a wide gap.
    fn after(&self, row: usize, label: &Label) -> String {
        let Some(row) = self.rows.get(row) else {
            return String::new();
        };
        let mut out = String::new();
        let mut end = label.right;
        let bits = row.bits.iter().enumerate().skip(label.last + 1);
        let first = Some(label.rest.clone()).filter(|r| !r.is_empty());
        if let Some(rest) = &first {
            out.push_str(rest);
            end = row.bits.get(label.last).map_or(end, |b| b.right);
        }
        for (i, bit) in bits {
            let gap = bit.left - end;
            let far = if out.is_empty() {
                45.0
            } else {
                bit.height.max(2.0) * 2.0
            };
            if gap > far || begins_label(row, i) || beside(&bit.text) && gap > 1.0 {
                break;
            }
            out.push_str(&bit.text);
            end = bit.right;
        }
        cut(&out).to_owned()
    }

    fn value(&self, labels: &[&str]) -> String {
        labels
            .iter()
            .filter_map(|label| self.find(label, 0))
            .map(|(row, label)| self.after(row, &label))
            .find(|v| !v.is_empty())
            .unwrap_or_default()
    }
}

/// Whether two bits are parts of one number: some programs give every letter, or what stands behind the point, as a word of its own.
fn one_number(a: &Bit, b: &Bit) -> bool {
    let of = |text: &str| {
        let c = |c: char| c.is_ascii_digit() || matches!(c, '.' | ',' | '-' | '¥' | '%');
        text.chars().all(c)
    };
    let gap = (b.left - a.right) / a.height.max(1.0);
    let touch = (-0.4..0.15).contains(&gap) && of(&a.text) && of(&b.text);
    let open = a.text.ends_with(['.', ',', '-', '¥']) || b.text.starts_with(['.', ',', '%']);
    let letters = a.text.len() == 1 || b.text.len() == 1;
    touch && (open || letters) && !(a.text.contains('.') && b.text.contains('.'))
}

/// Whether a label begins with this bit.
fn begins_label(row: &Row, at: usize) -> bool {
    LABELS.iter().any(|label| {
        row.find(label, at).is_some_and(|l| {
            l.first == at && row.bits.get(at).is_some_and(|b| l.left - b.left < 0.1)
        })
    })
}

/// A value without a label that is stuck to it.
fn cut(text: &str) -> &str {
    let ends = LABELS.iter().filter_map(|label| text.find(label));
    text.get(..ends.min().unwrap_or(text.len())).unwrap_or(text)
}

fn digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit())
}

/// Reads an invoice from the words of a PDF: all its pages. The words may come in any order.
///
/// What it cannot find stays empty, so look at [`Invoice::doubts`] before you trust it.
pub fn invoice_from_words(words: &[Word]) -> Result<Invoice, Error> {
    if words.len() > 200_000 {
        return Err(Error::TooLarge);
    }
    let page = Page::new(words);
    let mut out = Invoice::default();
    let titles = page.rows.iter().map(|r| kind_of_title(&r.text()));
    // The words 通行费 and 行程单 are found on others, too: a title says 发票 or stands alone.
    out.kind = titles
        .into_iter()
        .find(|k| *k != Kind::Unknown)
        .unwrap_or_default();
    if several(&page) {
        return Err(Error::Several);
    }
    numbers(&page, &mut out);
    if out.number.is_empty() {
        return Err(Error::NotInvoice);
    }
    parties(&page, &mut out);
    amounts(&page, &mut out);
    lines(&page, &mut out);
    table(&page, &mut out);
    foot(&page, &mut out);
    if out.kind == Kind::Unknown {
        out.kind = kind_of_number(&out.code);
    }
    if out.kind == Kind::Rail {
        rail(&page, &mut out);
    }
    out.red |= out.total.is_some_and(|t| t < 0) || !out.replaces.is_empty();
    for party in [&mut out.buyer, &mut out.seller] {
        // As companies are registered.
        if !party.name.is_ascii() {
            party.name = party.name.replace('(', "（").replace(')', "）");
        }
    }
    Ok(out)
}

/// Whether several numbers are given, as when two invoices are in one PDF. One with several pages has its number on each.
fn several(page: &Page) -> bool {
    let of = |(i, row): (usize, &Row)| {
        // 被红冲蓝字数电发票号码: the one it takes back.
        let text = row.text();
        if ["蓝字", "红冲", "正数"].iter().any(|w| text.contains(w)) {
            return None;
        }
        let number = page.after(i, &row.find("发票号码:", 0)?);
        Some(number).filter(|n| digits(n) && matches!(n.len(), 8 | 20))
    };
    let mut all = page.rows.iter().enumerate().filter_map(of);
    let first = all.next();
    all.any(|n| Some(n) != first)
}

fn numbers(page: &Page, out: &mut Invoice) {
    let clean = |text: String| if digits(&text) { text } else { String::new() };
    out.number = clean(page.value(&["发票号码:", "发票号码", "电子发票号码:"]));
    out.code = clean(page.value(&["发票代码:", "发票代码"]));
    out.check_code = clean(page.value(&["校验码:", "校验码"]));
    out.date = day(&page.value(&["开票日期:", "开票日期", "填开日期:"]));
    // Some have their labels as a picture: the numbers are known by their length and stand in the upper right.
    let all = || {
        page.rows
            .iter()
            .flat_map(|r| &r.bits)
            .filter(|b| digits(&b.text))
    };
    let long = |n: usize| all().find(|b| b.text.len() == n);
    if out.number.len() != 20 && out.number.len() != 8 {
        out.number.clear();
        if out.code.is_empty()
            && let Some(bit) = long(20).filter(|_| long(12).is_none())
        {
            out.number.clone_from(&bit.text);
        } else if let Some(code) = long(12).or_else(|| long(10)) {
            out.code.clone_from(&code.text);
            let near = |b: &&Bit| b.text.len() == 8 && b.y >= code.y && b.left > code.left - 30.0;
            out.number = all().find(near).map(|b| b.text.clone()).unwrap_or_default();
        }
    }
    if out.date.is_none() {
        let dated = |row: &Row| {
            let text = row.text();
            let at = text.find('年').filter(|_| text.contains('日'))?;
            let from = text.get(..at)?.char_indices().rev().take(4).last()?.0;
            day(text.get(from..)?)
        };
        out.date = page.rows.iter().find_map(dated);
    }
}

/// Buyer and seller: beside each other on new ones, one under the other on older ones.
fn parties(page: &Page, out: &mut Invoice) {
    let mut names = Vec::new();
    let mut tax = Vec::new();
    for (i, row) in page.rows.iter().enumerate() {
        for (label, to) in [("名称:", &mut names), ("识别号:", &mut tax)] {
            let mut from = 0;
            while let Some(found) = row.find(label, from) {
                from = found.last + 1;
                to.push((i, found));
            }
        }
    }
    names.retain(|(i, l)| {
        // 项目名称: and the like are no names of anybody.
        let before = page.rows.get(*i).and_then(|r| r.bits.get(l.first));
        before.is_none_or(|b| {
            !["项目名称", "服务名称", "货物名称"]
                .iter()
                .any(|n| b.text.contains(n))
        })
    });
    // Beside each other, the buyer on the left, even if one stands a little higher; or the buyer above.
    let side = |all: &mut Vec<(usize, Label)>| {
        all.truncate(2);
        let far = |a: &(usize, Label), b: &(usize, Label)| (a.1.left - b.1.left).abs() > 40.0;
        let across = matches!(all.as_slice(), [a, b] if far(a, b));
        if across {
            all.sort_by(|a, b| a.1.left.total_cmp(&b.1.left));
        }
        across
    };
    let across = side(&mut names);
    side(&mut tax);
    for (n, party) in [&mut out.buyer, &mut out.seller].into_iter().enumerate() {
        if let Some((row, label)) = names.get(n) {
            let end = names
                .get(n + 1)
                .filter(|_| across)
                .map_or(f64::MAX, |(_, l)| l.left);
            party.name = if across {
                boxed(page, *row, label, end)
            } else {
                page.after(*row, label)
            };
        }
        if let Some((row, label)) = tax.get(n) {
            party.tax_number = page.after(*row, label);
        }
    }
    let both = |labels: &[&str]| -> Vec<String> {
        let of = |label: &str| {
            let rows = page.rows.iter().enumerate();
            let found = rows.filter_map(|(i, r)| Some(page.after(i, &r.find(label, 0)?)));
            found.collect::<Vec<_>>()
        };
        labels
            .iter()
            .map(|l| of(l))
            .find(|f| !f.is_empty())
            .unwrap_or_default()
    };
    if !across {
        let (places, banks) = (
            both(&["地址、电话:", "地址电话:"]),
            both(&["开户行及账号:", "开户行及帐号:"]),
        );
        for (n, party) in [&mut out.buyer, &mut out.seller].into_iter().enumerate() {
            party.address = places.get(n).cloned().unwrap_or_default();
            party.bank = banks.get(n).cloned().unwrap_or_default();
        }
    }
}

/// A name in a box: it may go on in the next row, or stand a little above and below its label.
fn boxed(page: &Page, row: usize, label: &Label, end: f64) -> String {
    let Some(y) = page.rows.get(row).map(|r| r.y) else {
        return String::new();
    };
    let mut out = page.after(row, label);
    for (i, near) in page.rows.iter().enumerate() {
        let off = near.y - y;
        if i == row || off.abs() > 4.6 || off < 0.0 && !out.is_empty() && off < -4.0 {
            continue;
        }
        let bits = near
            .bits
            .iter()
            .filter(|b| b.left > label.right - 1.0 && b.right < end - 3.0);
        let text: String = bits
            .filter(|b| !beside(&b.text) && b.left < label.right + 12.0)
            .map(|b| b.text.as_str())
            .collect();
        let labelled = near
            .bits
            .iter()
            .any(|b| b.text.contains(':') || b.text.contains("识别号"));
        if labelled || digits(&text) || text.is_empty() {
            continue;
        }
        if off < 0.0 {
            out.insert_str(0, &text);
        } else {
            out.push_str(&text);
        }
    }
    out
}

/// The amounts of a row with `¥` before them.
fn marked(row: &Row) -> Vec<i64> {
    let text: Vec<&str> = row.bits.iter().map(|b| b.text.as_str()).collect();
    let joined = text.join(" ");
    let mut out = Vec::new();
    for (at, _) in joined.match_indices('¥') {
        let before = joined.get(..at).unwrap_or_default().trim_end();
        let rest = joined
            .get(at + '¥'.len_utf8()..)
            .unwrap_or_default()
            .trim_start();
        let end = rest.find(|c: char| !c.is_ascii_digit() && !matches!(c, '.' | ',' | '-'));
        let number = rest.get(..end.unwrap_or(rest.len())).unwrap_or_default();
        if let Some(amount) = fen(number) {
            out.push(if before.ends_with('-') {
                -amount
            } else {
                amount
            });
        }
    }
    out
}

fn amounts(page: &Page, out: &mut Invoice) {
    let mut all = Vec::new();
    for row in &page.rows {
        let found = marked(row);
        let text = row.text();
        if text.contains("小写") {
            // On a paper with only one amount in this row it is the last one.
            out.total = out.total.or(found.last().copied());
        } else if text.contains("合计") && !text.contains("价税合计") {
            out.net = found.first().copied().or(out.net);
            out.tax = found.get(1).copied().or(out.tax);
        }
        all.extend(found);
        if out.words.is_empty() {
            let mut bits = row.bits.iter().filter_map(|b| {
                let word = b.text.rsplit(')').next().unwrap_or_default();
                let clean =
                    word.trim_start_matches(|c: char| !"零壹贰叁肆伍陆柒捌玖负".contains(c));
                of_words(clean).ok().map(|_| clean.to_owned())
            });
            out.words = bits.next().unwrap_or_default();
        }
    }
    // Rows are not always where one expects them: what adds up is right.
    if out.total.is_none() || out.net.is_none() {
        let sums = |a: i64, b: i64| all.iter().copied().find(|c| a.checked_add(b) == Some(*c));
        let found = all.iter().enumerate().find_map(|(i, a)| {
            let mut rest = all.iter().skip(i + 1);
            rest.find_map(|b| Some((*a, *b, sums(*a, *b)?)))
        });
        if let Some((a, b, total)) = found.filter(|f| f.0 != 0 && f.1 != 0) {
            let (net, tax) = if a.abs() >= b.abs() { (a, b) } else { (b, a) };
            (out.net, out.tax, out.total) = (Some(net), Some(tax), Some(total));
        } else {
            // Without tax there are two that are the same.
            let same = out.net.is_none() && all.len() == 2 && all.first() == all.get(1);
            out.total = out.total.or(of_words(&out.words).ok()).or(if same {
                all.first().copied()
            } else {
                None
            });
            if same {
                out.net = out.total;
            }
        }
    }
}

/// The columns of the list, by the middle of their heads.
#[derive(Default)]
struct Columns {
    /// Where names end.
    name: f64,
    spec: Option<(f64, f64)>,
    unit: Option<(f64, f64)>,
    quantity: Option<(f64, f64)>,
    price: Option<(f64, f64)>,
    /// Those of special trades, as the number of a house.
    others: Vec<(String, (f64, f64))>,
    amount: f64,
}

impl Columns {
    fn of(row: &Row) -> Option<Self> {
        let at = |names: &[&str]| {
            let found = names.iter().find_map(|n| row.find(n, 0));
            found.map(|l| (l.left, l.right))
        };
        let amount = at(&["金额"])?;
        at(&["税额"])?;
        let name = at(&["项目名称", "服务名称", "货物或应税劳务"])?;
        let (spec, unit) = (at(&["规格型号", "规格"]), at(&["单位"]));
        let (quantity, price) = (at(&["数量"]), at(&["单价"]));
        let heads = [spec, unit, quantity, price, Some(amount)];
        let known = |b: &&Bit| {
            let mut all = heads.iter().flatten().chain([&name]);
            all.any(|h| b.left > h.0 - 0.5 && b.right < h.1 + 0.5)
        };
        let rest = row.bits.iter().filter(|b| b.right < amount.0 && !known(b));
        let others = joined(rest);
        let all = heads
            .iter()
            .flatten()
            .copied()
            .chain(others.iter().map(|o| o.1));
        let next = all
            .map(|h| h.0)
            .filter(|l| *l > name.0)
            .fold(f64::MAX, f64::min);
        Some(Self {
            name: (name.1 + next) / 2.0,
            spec,
            unit,
            quantity,
            price,
            others,
            amount: amount.0,
        })
    }
}

/// Words next to each other made one: heads are often spread out.
fn joined<'a>(bits: impl Iterator<Item = &'a Bit>) -> Vec<(String, (f64, f64))> {
    let mut out: Vec<(String, (f64, f64))> = Vec::new();
    for bit in bits {
        match out.last_mut() {
            Some((text, (_, right))) if bit.left - *right < 5.0 && text.chars().count() == 1 => {
                text.push_str(&bit.text);
                *right = bit.right;
            }
            _ => out.push((bit.text.clone(), (bit.left, bit.right))),
        }
    }
    out
}

/// How far a word is from the head it may belong to: a long one begins or ends where its head does.
fn distance(bit: &Bit, (left, right): (f64, f64)) -> f64 {
    let own = (middle(bit) - f64::midpoint(left, right)).abs();
    own.min((bit.left - left).abs())
        .min((bit.right - right).abs())
}

fn is_rate(text: &str) -> bool {
    let number = text.strip_suffix('%').is_some_and(|n| decimal(n).is_some());
    number || matches!(text, "免税" | "不征税")
}

fn lines(page: &Page, out: &mut Invoice) {
    let mut columns: Option<Columns> = None;
    let mut last = 0.0;
    for row in &page.rows {
        let text = row.text();
        if let Some(found) = Columns::of(row) {
            columns = Some(found);
            last = row.y;
            continue;
        }
        let Some(heads) = &columns else { continue };
        let ends = ["合计", "小计", "价税合计"]
            .iter()
            .any(|n| text.starts_with(n) || text.contains("价税合计"));
        if ends || row.bits.iter().any(|b| b.text.starts_with('¥')) {
            columns = None;
            continue;
        }
        let first = row.bits.iter().any(|b| {
            b.left > heads.amount - 5.0 && (is_rate(&b.text) || decimal(&b.text).is_some())
        });
        if first {
            out.lines.push(line(row, heads, &mut out.more));
            last = row.y;
        } else if row.y - last < 8.0
            && let Some(line) = out.lines.last_mut()
        {
            // The rest of a long name, or of a long number.
            let mut others = Vec::new();
            let more = line_more(row, heads, &mut others);
            line.name.push_str(&more.name);
            line.spec.push_str(&more.spec);
            line.unit.push_str(&more.unit);
            for (name, text) in others {
                put_more(&mut out.more, name, &text);
            }
            last = row.y;
        }
    }
}

fn middle(bit: &Bit) -> f64 {
    f64::midpoint(bit.left, bit.right)
}

/// Puts a bit that stands before the amount into the column it belongs to.
fn place(bit: &Bit, heads: &Columns, line: &mut Line, more: &mut Vec<(String, String)>) {
    if bit.left < heads.name {
        line.name.push_str(&bit.text);
        return;
    }
    let number = decimal(&bit.text).is_some();
    let far = |head: Option<(f64, f64)>| head.map_or(f64::MAX, |h| distance(bit, h));
    let digits = |head| if number { far(head) } else { f64::MAX };
    let mut other = String::new();
    let near = heads
        .others
        .iter()
        .map(|(name, at)| (distance(bit, *at), name));
    let near = near.min_by(|a, b| a.0.total_cmp(&b.0));
    let mut to = [
        (far(heads.spec), &mut line.spec),
        (far(heads.unit), &mut line.unit),
        (digits(heads.quantity), &mut line.quantity),
        (digits(heads.price), &mut line.price),
        (near.map_or(f64::MAX, |n| n.0), &mut other),
    ];
    to.sort_by(|a, b| a.0.total_cmp(&b.0));
    if let Some((far, text)) = to.into_iter().next()
        && far < f64::MAX
    {
        text.push_str(&bit.text);
    }
    if let Some((_, name)) = near.filter(|_| !other.is_empty()) {
        more.push((name.clone(), other));
    }
}

fn line(row: &Row, heads: &Columns, more: &mut Vec<(String, String)>) -> Line {
    let mut out = Line::default();
    let bits = &row.bits;
    // *** may stand for the rate, for the tax, or for both.
    let stars = |b: &Bit| b.text.starts_with("**") && b.left > heads.amount;
    let at = bits
        .iter()
        .rposition(|b| b.left > heads.name && is_rate(&b.text))
        .or_else(|| bits.iter().position(stars));
    // The amount is the last number before the rate; without a rate, the first one under its head.
    let amount = match at {
        Some(at) => bits
            .iter()
            .take(at)
            .rposition(|b| fen(&b.text).is_some() && b.left > heads.name),
        None => bits
            .iter()
            .position(|b| fen(&b.text).is_some() && b.right > heads.amount),
    };
    if let Some(at) = at {
        out.rate = bits.get(at).and_then(|b| rate(&b.text));
        out.tax = bits.iter().skip(at + 1).find_map(|b| fen(&b.text));
    } else if let Some(at) = amount {
        out.tax = bits.iter().skip(at + 1).find_map(|b| fen(&b.text));
    }
    out.amount = amount.and_then(|a| bits.get(a)).and_then(|b| fen(&b.text));
    for bit in bits.iter().take(amount.or(at).unwrap_or(bits.len())) {
        place(bit, heads, &mut out, more);
    }
    out
}

fn line_more(row: &Row, heads: &Columns, more: &mut Vec<(String, String)>) -> Line {
    let mut out = Line::default();
    for bit in row
        .bits
        .iter()
        .filter(|b| b.left < heads.amount && !beside(&b.text))
    {
        place(bit, heads, &mut out, more);
    }
    out
}

/// Goes on with the last value of that name.
fn put_more(all: &mut Vec<(String, String)>, name: String, text: &str) {
    match all.iter_mut().rev().find(|m| m.0 == name) {
        Some(last) => last.1.push_str(text),
        None => all.push((name, text.to_owned())),
    }
}

/// The table under the sums that some trades have: who travelled, or what was carried from where to where.
fn table(page: &Page, out: &mut Invoice) {
    let mut under = false;
    let mut heads: Vec<(String, (f64, f64))> = Vec::new();
    for row in &page.rows {
        let text = row.text();
        if text.contains("价税合计") || text.contains("开票人:") {
            (under, heads) = (false, Vec::new());
        } else if !marked(row).is_empty() {
            under = text.contains("合计");
        } else if under && heads.is_empty() {
            heads = joined(row.bits.iter().filter(|b| !beside(&b.text)));
            // Something else than a table.
            under = heads.len() >= 3;
        } else if under {
            let first = heads.first().map_or(0.0, |h| h.1.1);
            let begins = row.bits.iter().any(|b| b.left < first);
            for bit in &row.bits {
                let near = |a: &&(String, (f64, f64))| distance(bit, a.1);
                let head = heads.iter().min_by(|a, b| near(a).total_cmp(&near(b)));
                let Some((name, _)) = head else { continue };
                if begins {
                    out.more.push((name.clone(), bit.text.clone()));
                } else {
                    put_more(&mut out.more, name.clone(), &bit.text);
                }
            }
        }
    }
}

/// Who wrote it, and the notes.
fn foot(page: &Page, out: &mut Invoice) {
    out.drawer = page.value(&["开票人:"]);
    let name = |labels: &[&str]| {
        page.value(labels)
            .trim_end_matches([';', ',', '。'])
            .to_owned()
    };
    out.payee = name(&["收款人:"]);
    out.reviewer = name(&["复核人:", "复核:"]);
    let last = page.rows.iter().rposition(|r| r.text().contains("小写"));
    let Some(from) = last else { return };
    let letters = page.rows.iter().skip(from).flat_map(|r| &r.bits);
    let side = letters
        .filter(|b| matches!(b.text.as_str(), "备" | "注" | "备注"))
        .map(|b| b.right)
        .reduce(f64::max);
    let mut notes = Vec::new();
    for row in page.rows.iter().skip(from + 1) {
        if row.find("开票人:", 0).is_some() {
            break;
        }
        let bits = row
            .bits
            .iter()
            .filter(|b| side.is_none_or(|s| b.left > s) && !beside(&b.text));
        let text: Vec<&str> = bits.map(|b| b.text.as_str()).collect();
        if !text.is_empty() && side.is_some() {
            notes.push(text.join(" "));
        }
    }
    out.note = notes.join("\n");
    let digits = |label: &str| {
        let (_, rest) = out.note.split_once(label)?;
        let rest = rest.trim_start_matches([':', ' ']);
        let number: String = rest.chars().take_while(char::is_ascii_digit).collect();
        Some(number).filter(|n| !n.is_empty())
    };
    let found = ["蓝字数电发票号码", "蓝字数电票号码", "蓝字发票号码", "号码"];
    if out.note.contains("红冲") || out.note.contains("对应正数发票") {
        out.replaces = found.iter().find_map(|l| digits(l)).unwrap_or_default();
    }
}

/// A ticket by rail has a page of its own kind.
fn rail(page: &Page, out: &mut Invoice) {
    let mut trip = Trip::default();
    let mut leg = Leg::default();
    let (mut number, mut stations) = (None, Vec::new());
    for row in &page.rows {
        let text = row.text();
        for (at, bit) in row.bits.iter().enumerate() {
            let word = bit.text.as_str();
            let mut chars = word.chars();
            let train = chars.next().is_some_and(|c| "GDCZTKYSL".contains(c));
            if train && word.len() <= 6 && digits(chars.as_str()) {
                word.clone_into(&mut leg.number);
                number = Some(middle(bit));
            }
            if word.ends_with('站') && word.chars().count() > 1 {
                stations.push((bit.left, word.trim_end_matches('站').to_owned()));
            }
            if word.ends_with("座") || word.ends_with('卧') {
                word.clone_into(&mut leg.class);
            }
            let id = word.contains("****") && word.len() >= 15;
            if id {
                let at_name = word.find(|c: char| !c.is_ascii()).unwrap_or(word.len());
                let (id, name) = word.split_at_checked(at_name).unwrap_or((word, ""));
                id.clone_into(&mut trip.id);
                name.clone_into(&mut trip.passenger);
                if name.is_empty()
                    && let Some(next) = row.bits.get(at + 1)
                {
                    next.text.clone_into(&mut trip.passenger);
                }
            }
        }
        if text.contains('开') && text.contains('年') && leg.date.is_none() {
            leg.date = day(&text);
            let clock = text.split('日').nth(1).unwrap_or_default();
            leg.time = time(clock.split('开').next().unwrap_or_default());
        }
        if let Some((coach, rest)) = text.split_once('车')
            && let Some((seat, _)) = rest.split_once('号')
            && seat.len() <= 4
        {
            let coach: String = coach
                .chars()
                .rev()
                .take_while(char::is_ascii_digit)
                .collect();
            let coach: String = coach.chars().rev().collect();
            leg.seat = format!("{coach}车{seat}号");
        }
        if text.contains("票价") {
            trip.fare = marked(row).first().copied();
        }
        for remark in ["始发改签", "变更到站", "退票费", "退票"] {
            if text.contains(remark) && trip.remark.is_empty() {
                remark.clone_into(&mut trip.remark);
            }
        }
    }
    // The train stands between the two.
    if let (Some(number), [a, b, ..]) = (number, stations.as_slice()) {
        let (from, to) = if a.0 < number { (a, b) } else { (b, a) };
        leg.from.clone_from(&from.1);
        leg.to.clone_from(&to.1);
    }
    trip.ticket = page.value(&["电子客票号:"]);
    if out.buyer.name.is_empty() || out.buyer.name.contains(':') {
        out.buyer.name = page.value(&["购买方名称:"]);
    }
    if out.buyer.tax_number.is_empty() {
        out.buyer.tax_number = page.value(&["统一社会信用代码:"]);
    }
    out.total = out.total.or(trip.fare);
    trip.legs.push(leg);
    out.trip = Some(trip);
}
