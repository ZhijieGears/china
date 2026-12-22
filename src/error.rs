use std::fmt;

/// Why something could not be done. [`Error::code`] is what programs go by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// Too many or too few characters.
    BadLength,
    /// A character that cannot be there.
    BadCharacter,
    /// The last character does not fit the others: somebody mistyped it.
    BadCheck,
    /// No such place, or no such network.
    BadRegion,
    /// No such day.
    BadDate,
    /// No amount in words.
    BadWords,
    /// No invoice, or none this can read.
    NotInvoice,
    /// A file with several invoices: read them one by one.
    Several,
    /// It cannot be read.
    Damaged,
    /// It is larger than you allow.
    TooLarge,
    /// A key that cannot be right: which.
    BadKey(&'static str),
    /// Something that is asked for cannot be so, or is missing: which field.
    BadField(&'static str),
    /// The same in a line of an invoice: which line, from 0, and which field.
    BadLine(usize, &'static str),
}

impl Error {
    /// What it is called: never changes once published.
    pub fn code(&self) -> &'static str {
        match self {
            Self::BadLength => "bad_length",
            Self::BadCharacter => "bad_character",
            Self::BadCheck => "bad_check",
            Self::BadRegion => "bad_region",
            Self::BadDate => "bad_date",
            Self::BadWords => "bad_words",
            Self::NotInvoice => "not_invoice",
            Self::Several => "several",
            Self::Damaged => "damaged",
            Self::TooLarge => "too_large",
            Self::BadKey(_) => "bad_key",
            Self::BadField(_) => "bad_field",
            Self::BadLine(..) => "bad_line",
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BadKey(which) | Self::BadField(which) => write!(f, "{}: {which}", self.code()),
            Self::BadLine(line, which) => write!(f, "bad_line: {line}: {which}"),
            _ => f.write_str(self.code()),
        }
    }
}

impl std::error::Error for Error {}
