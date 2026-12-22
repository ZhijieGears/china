//! Numbers of people, companies, phones and cars.

use jiff::civil::Date;

use crate::error::Error;

/// What an identity card says by its number.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IdCard {
    /// All 18 digits, the last one may be `X`. A number of 15 digits is given as the one of 18 that took its place.
    pub number: String,
    /// Whose card it is.
    pub holder: Holder,
    /// The six digits of the place: where the number was first given, not where somebody lives.
    pub region: String,
    /// The day of birth.
    pub born: Date,
    /// Whether it is a woman's.
    pub female: bool,
}

/// Who holds an identity card.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Holder {
    /// A citizen: 居民身份证.
    Citizen,
    /// Somebody from Hong Kong who lives in the mainland: 港澳台居民居住证.
    HongKong,
    /// Somebody from Macau.
    Macau,
    /// Somebody from Taiwan.
    Taiwan,
    /// A foreigner who may stay for good: 外国人永久居留身份证, as given since December 2023.
    Foreigner,
}

/// A unified social credit code: 统一社会信用代码, the number of a company or another body.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CreditCode {
    /// All 18 letters and digits.
    pub number: String,
    /// The six digits of the place it was registered at.
    pub region: String,
    /// The nine letters and digits of the older 组织机构代码 in it, without `-`.
    pub organisation: String,
    /// Whether it is a business; if not, an authority, an association, a trade union and so on.
    pub business: bool,
}

/// Whose number a tax number is: 纳税人识别号.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TaxNumber {
    /// A company or another body.
    Company(CreditCode),
    /// A person, by their identity card.
    Person(IdCard),
    /// An older one, or one the tax office gave itself: 15 to 20 letters and digits, which nothing can check.
    Other(String),
}

/// The plate of a car.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plate {
    /// As it stands on the car, without spaces and dots.
    pub number: String,
    /// What kind of car it is.
    pub kind: PlateKind,
}

/// What a plate says of a car.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PlateKind {
    /// Any car: seven characters.
    Ordinary,
    /// Electric or the like: eight characters.
    Electric,
    /// Of a special use, by its last character: `学`, `挂`, `警`, `港`, `澳`, `试`, `超`.
    Special,
    /// Of an embassy or a consulate.
    Diplomat,
}

/// The digits and letters of a number somebody typed or a program printed, in capitals: spaces and the wide forms are gone.
fn tidy(text: &str) -> String {
    let narrow = |c: char| match c {
        '\u{FF01}'..='\u{FF5E}' => char::from_u32(u32::from(c) - 0xFEE0).unwrap_or(c),
        _ => c,
    };
    text.chars()
        .filter(|c| {
            !c.is_whitespace()
                && !matches!(c, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{FEFF}')
        })
        .map(|c| narrow(c).to_ascii_uppercase())
        .collect()
}

fn piece(text: &str, from: usize, to: usize) -> &str {
    text.get(from..to).unwrap_or_default()
}

/// The check character of an identity card, of its first 17 digits (GB 11643).
fn last_of_card(digits: &str) -> char {
    const WEIGHT: [u32; 17] = [7, 9, 10, 5, 8, 4, 2, 1, 6, 3, 7, 9, 10, 5, 8, 4, 2];
    let sum: u32 = digits
        .bytes()
        .zip(WEIGHT)
        .map(|(b, w)| u32::from(b - b'0') * w)
        .sum();
    "10X98765432"
        .chars()
        .nth((sum % 11) as usize)
        .unwrap_or('?')
}

/// Reads the number of an identity card, of 18 or of 15 digits.
///
/// ```
/// let card = china::id_card("11010519491231002x")?;
/// assert_eq!(card.born.to_string(), "1949-12-31");
/// assert!(card.female);
/// # Ok::<(), china::Error>(())
/// ```
pub fn id_card(text: &str) -> Result<IdCard, Error> {
    let mut number = tidy(text);
    if !matches!(number.chars().count(), 15 | 18) {
        return Err(Error::BadLength);
    }
    let digits = if number.len() == 15 { 15 } else { 17 };
    let clean = number.bytes().take(digits).all(|b| b.is_ascii_digit());
    if !clean || !number.is_ascii() {
        return Err(Error::BadCharacter);
    }
    if number.len() == 15 {
        // Those of 15 digits were given until 1999, to people born in this century.
        number.insert_str(6, "19");
        number.push(last_of_card(&number));
    } else if !number.ends_with(last_of_card(piece(&number, 0, 17))) {
        return Err(Error::BadCheck);
    }
    let holder = match (piece(&number, 0, 6), number.as_bytes().first()) {
        ("810000", _) => Holder::HongKong,
        ("820000", _) => Holder::Macau,
        ("830000", _) => Holder::Taiwan,
        (_, Some(b'1'..=b'8')) => Holder::Citizen,
        (_, Some(b'9')) => Holder::Foreigner,
        _ => return Err(Error::BadRegion),
    };
    let part = |from, to| piece(&number, from, to).parse::<i16>().unwrap_or(0);
    let born = i8::try_from(part(10, 12))
        .ok()
        .zip(i8::try_from(part(12, 14)).ok())
        .and_then(|(month, day)| Date::new(part(6, 10), month, day).ok())
        .filter(|day| day.year() >= 1850)
        .ok_or(Error::BadDate)?;
    Ok(IdCard {
        holder,
        region: piece(&number, 0, 6).to_owned(),
        born,
        female: part(16, 17) % 2 == 0,
        number,
    })
}

/// The check character of nine letters and digits (GB 11714).
fn last_of_organisation(eight: &str) -> char {
    const WEIGHT: [u32; 8] = [3, 7, 9, 10, 5, 8, 4, 2];
    let sum: u32 = eight
        .chars()
        .zip(WEIGHT)
        .map(|(c, w)| c.to_digit(36).unwrap_or(0) * w)
        .sum();
    match 11 - sum % 11 {
        10 => 'X',
        11 => '0',
        n => char::from_digit(n, 10).unwrap_or('0'),
    }
}

/// The check character of a credit code, of its first 17 (GB 32100).
fn last_of_code(first: &str) -> Option<char> {
    const LETTERS: &str = "0123456789ABCDEFGHJKLMNPQRTUWXY";
    let mut weight = 1;
    let mut sum = 0;
    for c in first.chars() {
        sum += LETTERS.find(c)? * weight;
        weight = weight * 3 % 31;
    }
    LETTERS.chars().nth((31 - sum % 31) % 31)
}

/// Reads a unified social credit code.
///
/// ```
/// let code = china::credit_code("91350100M000100Y43")?;
/// assert!(code.business);
/// assert_eq!(code.organisation, "M000100Y4");
/// # Ok::<(), china::Error>(())
/// ```
pub fn credit_code(text: &str) -> Result<CreditCode, Error> {
    let number = tidy(text);
    if number.chars().count() != 18 {
        return Err(Error::BadLength);
    }
    let last = last_of_code(piece(&number, 0, 17)).ok_or(Error::BadCharacter)?;
    let region = piece(&number, 2, 8);
    if !number.is_ascii() || !region.bytes().all(|b| b.is_ascii_digit()) {
        return Err(Error::BadCharacter);
    }
    if !number.ends_with(last) {
        return Err(Error::BadCheck);
    }
    // No authority that registers has this number.
    if number.starts_with('0') {
        return Err(Error::BadCharacter);
    }
    Ok(CreditCode {
        region: region.to_owned(),
        organisation: piece(&number, 8, 17).to_owned(),
        business: number.starts_with('9'),
        number,
    })
}

/// Reads an organisation code of nine letters and digits, with or without `-` before the last one: 组织机构代码, given until 2015.
///
/// ```
/// assert_eq!(china::organisation_code("D2143569-X")?, "D2143569X");
/// # Ok::<(), china::Error>(())
/// ```
pub fn organisation_code(text: &str) -> Result<String, Error> {
    let mut number = tidy(text);
    if number.len() == 10 && number.is_char_boundary(8) && piece(&number, 8, 9) == "-" {
        number.remove(8);
    }
    if number.chars().count() != 9 {
        return Err(Error::BadLength);
    }
    if !number.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return Err(Error::BadCharacter);
    }
    if !number.ends_with(last_of_organisation(piece(&number, 0, 8))) {
        return Err(Error::BadCheck);
    }
    Ok(number)
}

/// Reads the tax number of a company or a person, as an invoice has it: 纳税人识别号.
///
/// ```
/// use china::TaxNumber;
///
/// let number = china::tax_number("91350100M000100Y43")?;
/// assert!(matches!(number, TaxNumber::Company(code) if code.business));
/// # Ok::<(), china::Error>(())
/// ```
pub fn tax_number(text: &str) -> Result<TaxNumber, Error> {
    let number = tidy(text);
    if !(15..=20).contains(&number.chars().count()) {
        return Err(Error::BadLength);
    }
    if !number.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return Err(Error::BadCharacter);
    }
    if number.len() != 18 {
        return Ok(TaxNumber::Other(number));
    }
    if let Ok(card) = id_card(&number) {
        return Ok(TaxNumber::Person(card));
    }
    credit_code(&number).map(TaxNumber::Company)
}

/// Reads the number of a mobile phone in mainland China, and gives its eleven digits: `+86`, `0086`, spaces and `-` may stand in it.
///
/// ```
/// assert_eq!(china::mobile("+86 138-0013-8000")?, "13800138000");
/// # Ok::<(), china::Error>(())
/// ```
pub fn mobile(text: &str) -> Result<String, Error> {
    let number: String = tidy(text)
        .chars()
        .filter(|c| !matches!(c, '-' | '(' | ')'))
        .collect();
    let number = number
        .strip_prefix("+86")
        .or_else(|| number.strip_prefix("0086"))
        .or_else(|| number.strip_prefix("86").filter(|n| n.len() == 11))
        .unwrap_or(&number);
    if !number.bytes().all(|b| b.is_ascii_digit()) {
        return Err(Error::BadCharacter);
    }
    if number.len() != 11 {
        return Err(Error::BadLength);
    }
    if !matches!(number.as_bytes(), [b'1', b'3'..=b'9', ..]) {
        return Err(Error::BadRegion);
    }
    Ok(number.to_owned())
}

const PROVINCES: &str = "京津冀晋蒙辽吉黑沪苏浙皖闽赣鲁豫鄂湘粤桂琼渝川贵云藏陕甘青宁新";

/// Reads the plate of a car.
///
/// ```
/// use china::PlateKind;
///
/// assert_eq!(china::plate("京A·12345")?.kind, PlateKind::Ordinary);
/// assert_eq!(china::plate("粤b d12345")?.kind, PlateKind::Electric);
/// # Ok::<(), china::Error>(())
/// ```
pub fn plate(text: &str) -> Result<Plate, Error> {
    let number: String = tidy(text)
        .chars()
        .filter(|c| !matches!(c, '·' | '•' | '.' | '-' | '・'))
        .collect();
    let all: Vec<char> = number.chars().collect();
    let plain =
        |c: &char| c.is_ascii_digit() || (c.is_ascii_uppercase() && !matches!(c, 'I' | 'O'));
    let kind = match all.as_slice() {
        // 使014578, and 沪A0123领 as well as 沪A·123领 of the consulates.
        ['使', rest @ ..] if rest.len() == 6 && rest.iter().all(char::is_ascii_digit) => {
            PlateKind::Diplomat
        }
        [_, _, _, _, _, ..] if all.len() < 7 => return Err(Error::BadLength),
        [place, _, ..] if !PROVINCES.contains(*place) => return Err(Error::BadRegion),
        [_, office, ..] if !office.is_ascii_uppercase() || *office == 'I' => {
            return Err(Error::BadCharacter);
        }
        [_, _, rest @ .., last] if rest.len() == 4 && rest.iter().all(plain) => match last {
            '领' => PlateKind::Diplomat,
            '学' | '挂' | '警' | '港' | '澳' | '试' | '超' => PlateKind::Special,
            c if plain(c) => PlateKind::Ordinary,
            _ => return Err(Error::BadCharacter),
        },
        // Small cars have the letter first, large ones last.
        [_, _, rest @ ..] if rest.len() == 6 && rest.iter().all(plain) => {
            let digits = |part: &[char]| part.iter().all(char::is_ascii_digit);
            // The letter says what drives it: A to E a battery alone, F to K something else, too.
            let drive = |c: &char| matches!(c, 'A'..='H' | 'J' | 'K');
            let small = matches!(rest, [first, _, more @ ..] if drive(first) && digits(more));
            let large = matches!(rest, [more @ .., last] if drive(last) && digits(more));
            if !small && !large {
                return Err(Error::BadCharacter);
            }
            PlateKind::Electric
        }
        _ if !(7..=8).contains(&all.len()) => return Err(Error::BadLength),
        _ => return Err(Error::BadCharacter),
    };
    Ok(Plate { number, kind })
}
