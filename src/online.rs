//! What all that is asked elsewhere has in common: requests put together and signed, and what an answer can be.

use aws_lc_rs::digest::{SHA256, digest};
use aws_lc_rs::hmac::{HMAC_SHA256, Key, sign};
use http::{HeaderValue, Method, Request, Response};
use jiff::Timestamp;
use serde_json::Value;

use crate::error::Error;

/// What is new with every call: the time, and chance. Both come from the caller.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Call {
    /// Now.
    pub now: Timestamp,
    /// 16 to 32 letters and digits nobody can guess, other ones every time.
    pub random: String,
}

/// What a provider says to a request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer<T> {
    /// It did it, and this came of it.
    Done(T),
    /// It did not and will not.
    Refused(Why, Said),
    /// Nobody knows whether it did, or what is true: ask again later.
    Unknown(Said),
}

/// Why a provider refuses.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Why {
    /// The tax office has no such invoice.
    NotFound,
    /// There is one with this number, but it says something else: another day or amount.
    Differs,
    /// It is of today: ask tomorrow.
    TooNew,
    /// It is older than five years.
    TooOld,
    /// This invoice was asked for five times today, or there were too many requests.
    Often,
    /// We have not enough at the provider.
    Funds,
    /// Our keys or rights: nothing will work until somebody has put it right.
    Rights,
    /// Anything else: what we asked for cannot be done.
    Wrong,
}

impl Why {
    /// Its name in small letters.
    pub fn code(self) -> &'static str {
        match self {
            Self::NotFound => "not_found",
            Self::Differs => "differs",
            Self::TooNew => "too_new",
            Self::TooOld => "too_old",
            Self::Often => "often",
            Self::Funds => "funds",
            Self::Rights => "rights",
            Self::Wrong => "wrong",
        }
    }
}

/// What a provider said, in its own words.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Said {
    /// Its code.
    pub code: String,
    /// Its text: for those who look after the system.
    pub text: String,
    /// Its number of this request, which it asks for if one has a question; may be empty.
    pub trace: String,
}

/// What we call ourselves.
const AGENT: &str = concat!("china/", env!("CARGO_PKG_VERSION"));

pub(crate) fn request(
    address: &str,
    headers: &[(&'static str, &str)],
    body: Vec<u8>,
) -> Result<Request<Vec<u8>>, Error> {
    let mut out = Request::builder()
        .method(Method::POST)
        .uri(address)
        .header("accept", "application/json")
        .header("user-agent", AGENT);
    for (name, value) in headers {
        let mut value = HeaderValue::from_str(value).map_err(|_| Error::BadKey("id"))?;
        // So that it is not shown when somebody prints the request.
        value.set_sensitive(*name == "authorization");
        out = out.header(*name, value);
    }
    out.body(body).map_err(|_| Error::BadField("address"))
}

pub(crate) fn check_call(call: &Call) -> Result<(), Error> {
    if !(16..=32).contains(&call.random.len()) || !plain(&call.random) {
        return Err(Error::BadField("random"));
    }
    Ok(())
}

pub(crate) fn check_keys(id: &str, secret: &str) -> Result<(), Error> {
    if id.is_empty() || !plain(id) {
        return Err(Error::BadKey("id"));
    }
    if !visible(secret) {
        return Err(Error::BadKey("secret"));
    }
    Ok(())
}

/// Whether there is something, without spaces or line ends that came along when it was copied.
pub(crate) fn visible(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_graphic())
}

/// Whether it can stand in an address or between quotes.
pub(crate) fn plain(text: &str) -> bool {
    text.bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

pub(crate) fn hash(bytes: &[u8]) -> String {
    hex(digest(&SHA256, bytes).as_ref())
}

pub(crate) fn mac(key: &[u8], message: &str) -> Vec<u8> {
    let key = Key::new(HMAC_SHA256, key);
    sign(&key, message.as_bytes()).as_ref().to_vec()
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    let digit = |n: u8| char::from_digit(u32::from(n), 16).unwrap_or('0');
    let digits = bytes.iter().flat_map(|b| [digit(b >> 4), digit(b & 15)]);
    digits.collect()
}

/// An answer that was not understood: nobody knows.
pub(crate) fn unclear<T>(answer: &Response<Vec<u8>>) -> Answer<T> {
    Answer::Unknown(Said {
        code: "damaged".to_owned(),
        text: format!("status {}", answer.status().as_u16()),
        trace: String::new(),
    })
}

/// A text in a JSON value, by names with `/` between; empty if there is none. Numbers count, too.
pub(crate) fn text(value: &Value, path: &str) -> String {
    match find(value, path) {
        Some(Value::String(text)) => text.trim().to_owned(),
        Some(Value::Number(number)) => number.to_string(),
        _ => String::new(),
    }
}

pub(crate) fn find<'a>(value: &'a Value, path: &str) -> Option<&'a Value> {
    path.split('/')
        .try_fold(value, |value, name| value.get(name))
}

pub(crate) fn list<'a>(value: &'a Value, path: &str) -> &'a [Value] {
    find(value, path)
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}
