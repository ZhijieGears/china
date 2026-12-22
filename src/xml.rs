//! XML gone through once, element by element, as each one ends.

use quick_xml::events::Event;
use quick_xml::{Reader, XmlVersion};

use crate::error::Error;

/// An element that has just ended. Names are without their prefixes: programs choose their own.
pub(crate) struct Node<'a> {
    pub name: &'a str,
    /// What it is in; empty for the outermost.
    pub parent: &'a str,
    /// Its own text, without spaces around it.
    pub text: &'a str,
    attributes: &'a [(String, String)],
}

impl Node<'_> {
    pub fn get(&self, name: &str) -> Option<&str> {
        let found = self.attributes.iter().find(|(n, _)| n == name);
        found.map(|(_, value)| value.as_str())
    }
}

#[derive(Default)]
struct Open {
    name: String,
    text: String,
    attributes: Vec<(String, String)>,
}

/// Nobody writes invoices deeper than that.
const DEEP: usize = 64;

pub(crate) fn walk(
    bytes: &[u8],
    mut each: impl FnMut(&Node<'_>) -> Result<(), Error>,
) -> Result<(), Error> {
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    let text = std::str::from_utf8(bytes).map_err(|_| Error::Damaged)?;
    let mut reader = Reader::from_str(text);
    let mut stack: Vec<Open> = Vec::new();
    let mut seen = false;
    loop {
        let event = reader.read_event().map_err(|_| Error::Damaged)?;
        let mut empty = false;
        match event {
            Event::Start(ref tag) | Event::Empty(ref tag) => {
                empty = matches!(event, Event::Empty(_));
                if stack.len() == DEEP || stack.is_empty() && seen {
                    return Err(Error::Damaged);
                }
                seen = true;
                let mut open = Open {
                    name: tag.local_name().as_ref().to_owned(),
                    ..Open::default()
                };
                for one in tag.attributes() {
                    let one = one.map_err(|_| Error::Damaged)?;
                    let value = one
                        .normalized_value(XmlVersion::Implicit1_0)
                        .map_err(|_| Error::Damaged)?;
                    let name = one.key.local_name().as_ref().to_owned();
                    open.attributes.push((name, value.into_owned()));
                }
                stack.push(open);
            }
            Event::End(_) => empty = true,
            Event::Text(ref part) => {
                if let Some(open) = stack.last_mut() {
                    open.text
                        .push_str(&part.xml_content(XmlVersion::Implicit1_0));
                }
            }
            Event::CData(ref part) => {
                if let Some(open) = stack.last_mut() {
                    open.text.push_str(part.as_ref());
                }
            }
            Event::GeneralRef(ref part) => {
                let c = match part.as_ref() {
                    "amp" => Some('&'),
                    "lt" => Some('<'),
                    "gt" => Some('>'),
                    "quot" => Some('"'),
                    "apos" => Some('\''),
                    _ => part.resolve_char_ref().ok().flatten(),
                };
                let open = stack.last_mut().ok_or(Error::Damaged)?;
                open.text.push(c.ok_or(Error::Damaged)?);
            }
            // Nothing may be declared, let alone fetched.
            Event::DocType(_) => return Err(Error::Damaged),
            Event::Eof if stack.is_empty() && seen => return Ok(()),
            Event::Eof => return Err(Error::Damaged),
            Event::Decl(_) | Event::PI(_) | Event::Comment(_) => {}
        }
        if empty {
            let open = stack.pop().ok_or(Error::Damaged)?;
            each(&Node {
                name: &open.name,
                parent: stack.last().map_or("", |p| p.name.as_str()),
                text: open.text.trim(),
                attributes: &open.attributes,
            })?;
        }
    }
}

/// The name of the outermost element, by the first few letters of a file; empty if it is no XML.
pub(crate) fn root(bytes: &[u8]) -> String {
    let mut reader = Reader::from_reader(bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes));
    let mut buffer = Vec::new();
    loop {
        buffer.clear();
        match reader.read_event_into(&mut buffer) {
            Ok(Event::Start(tag) | Event::Empty(tag)) => {
                return tag.local_name().as_ref().to_owned();
            }
            Ok(Event::Decl(_) | Event::PI(_) | Event::Comment(_)) => {}
            Ok(Event::Text(text)) if text.as_ref().trim().is_empty() => {}
            _ => return String::new(),
        }
    }
}
