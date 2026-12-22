//! Amounts in words, as cheques, contracts and invoices have them.

use crate::error::Error;

const DIGITS: [&str; 10] = ["零", "壹", "贰", "叁", "肆", "伍", "陆", "柒", "捌", "玖"];
const YI: u64 = 100_000_000;
const WAN: u64 = 10_000;

/// An amount in fen in words, as the tax office writes them: 金额大写.
///
/// ```
/// assert_eq!(china::in_words(1_640_902), "壹万陆仟肆佰零玖圆零贰分");
/// assert_eq!(china::in_words(100_000), "壹仟圆整");
/// assert_eq!(china::in_words(-150), "负壹圆伍角");
/// ```
pub fn in_words(fen: i64) -> String {
    let mut out = String::new();
    if fen < 0 {
        out.push('负');
    }
    let all = fen.unsigned_abs();
    let (yuan, jiao, rest) = (all / 100, all / 10 % 10, all % 10);
    if yuan > 0 {
        whole(yuan, &mut out);
        out.push('圆');
    }
    if jiao > 0 {
        out.push_str(digit(jiao));
        out.push('角');
    }
    if rest > 0 {
        if yuan > 0 && jiao == 0 {
            out.push('零');
        }
        out.push_str(digit(rest));
        out.push('分');
    }
    if all == 0 {
        out.push_str("零圆");
    }
    if jiao == 0 && rest == 0 {
        out.push('整');
    }
    out
}

fn digit(n: u64) -> &'static str {
    DIGITS.get(n as usize).copied().unwrap_or_default()
}

fn whole(n: u64, out: &mut String) {
    let (unit, name) = match n {
        YI.. => (YI, '亿'),
        WAN.. => (WAN, '万'),
        _ => return four(n, out),
    };
    whole(n / unit, out);
    out.push(name);
    let rest = n % unit;
    if rest > 0 {
        if rest < unit / 10 {
            out.push('零');
        }
        whole(rest, out);
    }
}

fn four(n: u64, out: &mut String) {
    let mut gap = false;
    for (place, name) in [(1000, "仟"), (100, "佰"), (10, "拾"), (1, "")] {
        let d = n / place % 10;
        if d == 0 {
            gap = n >= place * 10;
            continue;
        }
        if gap {
            out.push('零');
        }
        gap = false;
        out.push_str(digit(d));
        out.push_str(name);
    }
}

/// Reads an amount in words and gives fen. Both ways to write a character are taken, `元` as well as `圆`, `正` as well as `整`.
///
/// ```
/// assert_eq!(china::of_words("人民币壹拾万零柒仟元伍角叁分")?, 10_700_053);
/// assert_eq!(china::of_words("一百二十元整")?, 12_000);
/// # Ok::<(), china::Error>(())
/// ```
pub fn of_words(text: &str) -> Result<i64, Error> {
    let text: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    let mut text = text.as_str();
    for before in ["人民币", ":", "：", "￥", "¥"] {
        text = text.strip_prefix(before).unwrap_or(text);
    }
    let positive = ["(负数)", "（负数）", "负"]
        .iter()
        .find_map(|less| text.strip_prefix(less));
    let amount = read(positive.unwrap_or(text)).ok_or(Error::BadWords)?;
    Ok(if positive.is_some() { -amount } else { amount })
}

fn read(text: &str) -> Option<i64> {
    let (yuan, small) = match text.split_once(['圆', '元', '圓']) {
        Some((yuan, small)) => (Some(read_whole(yuan)?), small),
        None => (None, text),
    };
    let mut chars = small.chars().peekable();
    let (mut fen, mut said) = (0, yuan.is_some());
    for (worth, name) in [(10, '角'), (1, '分')] {
        // 圆零贰分, and 圆零角贰分 as some printers fill it in.
        let mut ahead = chars.clone();
        let mut d = ahead.next().and_then(value);
        if d == Some(0) && ahead.peek().is_some_and(|c| *c != name) {
            chars.next();
            d = ahead.next().and_then(value);
        }
        if let Some(d) = d
            && ahead.next() == Some(name)
        {
            fen += d * worth;
            said = true;
            chars = ahead;
        }
    }
    if matches!(chars.peek(), Some('整' | '正')) {
        chars.next();
    }
    if !said || chars.next().is_some() {
        return None;
    }
    yuan.unwrap_or(0).checked_mul(100)?.checked_add(fen)
}

fn read_whole(text: &str) -> Option<i64> {
    for (names, unit) in [(['亿', '億'], YI), (['万', '萬'], WAN)] {
        if let Some((above, below)) = text.rsplit_once(names) {
            let above = read_whole(above)?;
            let below = if below.is_empty() {
                0
            } else {
                read_whole(below)?
            };
            let unit = i64::try_from(unit).ok()?;
            if above == 0 || below >= unit || unit < 100_000 && above >= unit {
                return None;
            }
            return above.checked_mul(unit)?.checked_add(below);
        }
    }
    read_four(text)
}

fn read_four(text: &str) -> Option<i64> {
    let (mut sum, mut last, mut below) = (0, None, 10_000);
    for c in text.chars() {
        if let Some(d) = value(c) {
            if last.is_some_and(|l| l != 0) {
                return None;
            }
            last = Some(d);
            continue;
        }
        let place = match c {
            '拾' | '十' => 10,
            '佰' | '百' => 100,
            '仟' | '千' => 1000,
            _ => return None,
        };
        // 十 alone is ten.
        let d = match last.take() {
            None if place == 10 && sum == 0 => 1,
            Some(d) if d > 0 => d,
            _ => return None,
        };
        if place >= below {
            return None;
        }
        sum += d * place;
        below = place;
    }
    (!text.is_empty()).then(|| sum + last.unwrap_or(0))
}

fn value(c: char) -> Option<i64> {
    Some(match c {
        '零' | '〇' | '○' => 0,
        '壹' | '一' => 1,
        '贰' | '二' | '貳' | '两' => 2,
        '叁' | '三' | '參' | '叄' => 3,
        '肆' | '四' => 4,
        '伍' | '五' => 5,
        '陆' | '六' | '陸' => 6,
        '柒' | '七' => 7,
        '捌' | '八' => 8,
        '玖' | '九' => 9,
        _ => return None,
    })
}
