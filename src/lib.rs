#![cfg_attr(
    all(feature = "aliyun", feature = "tencent", feature = "baiwang"),
    doc = include_str!("../README.md")
)]
#![cfg_attr(
    not(all(feature = "aliyun", feature = "tencent", feature = "baiwang")),
    doc = "What only China has: numbers, amounts in words, invoices."
)]

#[cfg(feature = "aliyun")]
mod aliyun;
#[cfg(feature = "baiwang")]
mod baiwang;
#[cfg(feature = "online")]
#[cfg_attr(
    not(all(feature = "aliyun", feature = "tencent")),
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
#[cfg_attr(
    not(all(feature = "aliyun", feature = "tencent")),
    allow(dead_code, reason = "each provider needs only a part")
)]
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
#[cfg(feature = "baiwang")]
pub use baiwang::{
    BAIWANG_TOLD, Baiwang, BaiwangKeys, Because, Issued, Order, Part, Progress, Reversal,
    baiwang_told,
};
#[cfg(feature = "online")]
pub use check::{Checked, Checker, State};
pub use error::Error;
pub use ids::{
    CreditCode, Holder, IdCard, Plate, PlateKind, TaxNumber, credit_code, id_card, mobile,
    organisation_code, plate, tax_number,
};
#[cfg(feature = "invoice")]
pub use invoice::{
    Doubt, Invoice, Kind, Leg, Line, Party, Rate, Trip, invoice_from_code, split_tax,
};
pub use money::{in_words, of_words};
#[cfg(feature = "online")]
pub use online::{Answer, Call, Said, Why};
#[cfg(feature = "invoice")]
pub use read::read_invoice;
#[cfg(feature = "tencent")]
pub use tencent::{Tencent, TencentKeys};
#[cfg(feature = "invoice")]
pub use words::{Word, invoice_from_words};
