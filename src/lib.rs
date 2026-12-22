//! What only China has.

#[cfg(feature = "aliyun")]
mod aliyun;
#[cfg(feature = "online")]
#[cfg_attr(
    not(feature = "tencent"),
    allow(dead_code, reason = "each provider needs only a part")
)]
mod check;
mod error;
mod ids;
#[cfg(feature = "invoice")]
mod invoice;
mod money;
#[cfg(feature = "invoice")]
mod ofd;
#[cfg(feature = "online")]
mod online;
#[cfg(feature = "invoice")]
mod read;
#[cfg(feature = "tencent")]
mod tencent;
#[cfg(feature = "invoice")]
mod words;
#[cfg(feature = "invoice")]
mod xml;

#[cfg(feature = "aliyun")]
pub use aliyun::{Aliyun, AliyunKeys};
#[cfg(feature = "online")]
pub use check::{Checked, Checker, State};
pub use error::Error;
pub use ids::{
    CreditCode, Holder, IdCard, Plate, PlateKind, TaxNumber, credit_code, id_card, mobile,
    organisation_code, plate, tax_number,
};
#[cfg(feature = "invoice")]
pub use invoice::{Doubt, Invoice, Kind, Leg, Line, Party, Rate, Trip, invoice_from_code};
pub use money::{in_words, of_words};
#[cfg(feature = "online")]
pub use online::{Answer, Call, Said, Why};
#[cfg(feature = "invoice")]
pub use read::read_invoice;
#[cfg(feature = "tencent")]
pub use tencent::{Tencent, TencentKeys};
#[cfg(feature = "invoice")]
pub use words::{Word, invoice_from_words};
