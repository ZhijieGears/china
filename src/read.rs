//! The files invoices come in: the XML of the tax office, the one inside older OFD files, XBRL, and OFD.

use jiff::civil::Time;

use crate::error::Error;
use crate::invoice::{
    Invoice, Kind, Leg, Line, Trip, day, decimal, fen, kind_of_code, kind_of_number, kind_of_title,
    rate,
};
use crate::ofd::read_ofd;
use crate::xml::{Node, root, walk};

/// Reads an invoice from its file: XML or OFD. `most` is how many bytes it may have when unpacked.
///
/// A PDF is no such file: take the words out of it and give them to [`invoice_from_words`](crate::invoice_from_words). If it has an XML
/// file attached, give that to this function.
pub fn read_invoice(file: &[u8], most: usize) -> Result<Invoice, Error> {
    if file.len() > most {
        return Err(Error::TooLarge);
    }
    if file.starts_with(b"PK") {
        return read_ofd(file, most);
    }
    read_xml(file)
}

/// Whether the outermost element is one of an invoice.
pub(crate) fn is_invoice(bytes: &[u8]) -> bool {
    matches!(root(bytes).as_str(), "EInvoice" | "eInvoice" | "xbrl")
}

pub(crate) fn read_xml(bytes: &[u8]) -> Result<Invoice, Error> {
    let name = root(bytes);
    if name.is_empty() {
        return Err(Error::NotInvoice);
    }
    if !is_invoice(bytes) {
        return Err(Error::NotInvoice);
    }
    let mut book = Book::default();
    walk(bytes, |node| book.take(node))?;
    book.close()
}

/// What an invoice is made from. The formats share a table: a name means the same in all of them.
#[derive(Default)]
struct Book {
    out: Invoice,
    line: Line,
    /// Whether something of a line was read that has not ended.
    open: bool,
    trip: Trip,
    leg: Leg,
    /// The number it says in its head, and the time it was asked for: taken if nothing better comes.
    head: String,
    asked: String,
}

impl Book {
    fn take(&mut self, node: &Node<'_>) -> Result<(), Error> {
        let (name, parent, text) = (node.name, node.parent, node.text);
        match name {
            "IssuItemInformation"
            | "GoodsInfo"
            | "InformationOfTaxableGoodsOrServicesDetailItemsTuple" => {
                self.out.lines.push(std::mem::take(&mut self.line));
                self.open = false;
                return Ok(());
            }
            "ItineraryDetailInformation" | "DetailInformationOfAirTicketTuple" => {
                self.trip.legs.push(std::mem::take(&mut self.leg));
                return Ok(());
            }
            _ => {}
        }
        if text.is_empty() {
            return Ok(());
        }
        if parent == "LabelCode" || name == "LabelCode" || name == "LabelName" {
            self.label(parent, name, text);
            return Ok(());
        }
        let in_line = matches!(
            parent,
            "IssuItemInformation"
                | "GoodsInfo"
                | "InformationOfTaxableGoodsOrServicesDetailItemsTuple"
        );
        if in_line {
            return self.of_line(name, text);
        }
        if self.of_trip(parent, name, text)? {
            return Ok(());
        }
        self.of_head(parent, name, text)
    }

    fn label(&mut self, parent: &str, name: &str, text: &str) {
        match (parent, name) {
            ("InIssuType", "LabelCode") => self.out.red = text == "N",
            ("GeneralOrSpecialVAT", "LabelCode") => {
                self.out.kind = match text {
                    "01" => Kind::Special,
                    "02" => Kind::Ordinary,
                    "03" => Kind::Vehicle,
                    "04" => Kind::UsedVehicle,
                    "05" => Kind::Rail,
                    "06" => Kind::Air,
                    _ => Kind::Unknown,
                };
            }
            ("GeneralOrSpecialVAT" | "EInvoiceType", "LabelName") => {
                let kind = kind_of_title(text);
                if kind != Kind::Unknown {
                    self.out.kind = kind;
                }
            }
            _ => {}
        }
    }

    fn of_line(&mut self, name: &str, text: &str) -> Result<(), Error> {
        self.open = true;
        let line = &mut self.line;
        match name {
            "ItemName" | "Item" | "NameOfTaxableGoodsOrServices" => text.clone_into(&mut line.name),
            "SpecMod" | "Specification" => text.clone_into(&mut line.spec),
            "MeaUnits" | "MeasurementDimension" | "UnitOfGoodsOrServices" => {
                text.clone_into(&mut line.unit);
            }
            "Quantity" | "QuantityOfGoodsOrServices" => {
                line.quantity = decimal(text).ok_or(Error::Damaged)?;
            }
            "UnPrice" | "Price" | "UnitPriceOfGoodsOrServices" => {
                line.price = decimal(text).ok_or(Error::Damaged)?;
            }
            "Amount" | "AmountExcludingTax" => line.amount = amount(text)?,
            "TaxRate" | "TaxScheme" => line.rate = rate(text),
            "ComTaxAm" | "TaxAmount" => line.tax = amount(text)?,
            "TaxClassificationCode" | "Code" => text.clone_into(&mut line.tax_code),
            _ => {}
        }
        Ok(())
    }

    fn of_trip(&mut self, parent: &str, name: &str, text: &str) -> Result<bool, Error> {
        let (trip, leg) = (&mut self.trip, &mut self.leg);
        let to = match name {
            "NameOfPassenger" => &mut trip.passenger,
            "PassengerIdNumber" | "PassengerIdentificationNumber" => &mut trip.id,
            "ETicketNumber" => &mut trip.ticket,
            "DepartureStation" => &mut leg.from,
            "DestinationStation" => &mut leg.to,
            "TrainNumber" | "Flight" => &mut leg.number,
            "Carrier" => &mut leg.carrier,
            "SeatLevel" | "Class" if parent != "Header" => &mut leg.class,
            "LeftmarkArea" => &mut trip.remark,
            "Carriage" => {
                leg.seat.insert_str(0, text);
                return Ok(true);
            }
            "Seat" => {
                leg.seat.push_str(text);
                return Ok(true);
            }
            "TravelDate" | "CarrierDate" => {
                leg.date = day(text);
                return Ok(true);
            }
            "DepartureTime" => {
                leg.time = time(text);
                return Ok(true);
            }
            "Fare" => {
                trip.fare = amount(text)?;
                return Ok(true);
            }
            "FuelSurcharge" => {
                trip.fuel = amount(text)?;
                return Ok(true);
            }
            "CivilAviationDevelopmentFund" => {
                trip.fund = amount(text)?;
                return Ok(true);
            }
            "AmountRefunded" => {
                trip.refunded = amount(text)?;
                return Ok(true);
            }
            _ => return Ok(false),
        };
        // 上海 虹桥 has a space behind each part.
        *to = text.split_whitespace().collect::<Vec<_>>().join(" ");
        Ok(true)
    }

    fn of_head(&mut self, parent: &str, name: &str, text: &str) -> Result<(), Error> {
        let out = &mut self.out;
        let to = match name {
            "EIid" => &mut self.head,
            "RequestTime" => &mut self.asked,
            "InvoiceNumber"
            | "InvoiceNo"
            | "NumberOfInvoice"
            | "ElectronicInvoiceAirTransportReceiptNumber"
            | "ElectronicInvoiceRailwayETicketNumber" => &mut out.number,
            "InvoiceCode" | "CodeOfInvoice" => &mut out.code,
            "InvoiceCheckCode" | "IdentifyingCode" => &mut out.check_code,
            "OriginalInvoiceNo" | "OriginalInvoiceNumber" => &mut out.replaces,
            "SellerName" | "NameOfSeller" => &mut out.seller.name,
            "BuyerName" | "NameOfPurchaser" => &mut out.buyer.name,
            "SellerIdNum"
            | "SellerTaxID"
            | "TaxpayerIdentificationNumberUnifiedSocialCreditCodeOfSeller"
            | "UnifiedSocialCreditCodeOfSeller" => &mut out.seller.tax_number,
            "BuyerIdNum"
            | "BuyerTaxID"
            | "TaxpayerIdentificationNumberUnifiedSocialCreditCodeOfPurchaser"
            | "UnifiedSocialCreditCodeOfPurchaser" => &mut out.buyer.tax_number,
            "SellerAddr" | "SellerAddrTel" | "AddressPhoneNumberOfSeller" => {
                &mut out.seller.address
            }
            "BuyerAddr" | "BuyerAddrTel" | "AddressPhoneNumberOfPurchaser" => {
                &mut out.buyer.address
            }
            "SellerTelNum" => &mut out.seller.phone,
            "BuyerTelNum" => &mut out.buyer.phone,
            "SellerBankName" | "SellerFinancialAccount" | "DepositBankAndAccountNumberOfSeller" => {
                &mut out.seller.bank
            }
            "BuyerBankName"
            | "BuyerFinancialAccount"
            | "DepositBankAndAccountNumberOfPurchaser" => &mut out.buyer.bank,
            "SellerBankAccNum" => &mut out.seller.account,
            "BuyerBankAccNum" => &mut out.buyer.account,
            "TotalTax-includedAmountInChinese"
            | "TaxInclusiveTotalAmountWithWords"
            | "TaxIncludedAmountInWords" => &mut out.words,
            "Note" | "Remark" | "Remarks" => &mut out.note,
            "Drawer" | "InvoiceClerk" | "Issuer" => &mut out.drawer,
            "Payee" => &mut out.payee,
            "Checker" | "Reviewer" => &mut out.reviewer,
            "IssueTime" | "IssueDate" | "DateOfIssue" => {
                out.date = Some(day(text).ok_or(Error::Damaged)?);
                return Ok(());
            }
            "TotalAmWithoutTax" | "TaxExclusiveTotalAmount" | "TotalAmountExcludingTax" => {
                out.net = amount(text)?;
                return Ok(());
            }
            // Outside of a line it is the one of a ticket.
            "TotalTaxAm" | "TaxTotalAmount" | "TotalTaxAmount" | "TaxAmount" | "VatTaxAmount" => {
                out.tax = amount(text)?;
                return Ok(());
            }
            "TotalTax-includedAmount"
            | "TaxInclusiveTotalAmount"
            | "TaxIncludedAmountInFigures" => {
                out.total = amount(text)?;
                return Ok(());
            }
            "TotalAmount" => {
                if out.total.is_none() {
                    out.total = amount(text)?;
                }
                return Ok(());
            }
            "TypeOfInvoice" => {
                out.kind = kind_of_title(text);
                return Ok(());
            }
            "TypeCode" if parent == "eInvoice" => {
                out.red = text == "1";
                return Ok(());
            }
            // The QR code, as text or as a picture.
            "GraphCode" => {
                let mut parts = text.split(',');
                if let (Some("01"), Some(kind)) = (parts.next(), parts.next()) {
                    out.kind = kind_of_code(kind);
                }
                return Ok(());
            }
            _ => {
                if !known_elsewhere(parent, name) {
                    out.more.push((name.to_owned(), text.to_owned()));
                }
                return Ok(());
            }
        };
        text.clone_into(to);
        Ok(())
    }

    fn close(self) -> Result<Invoice, Error> {
        let Self {
            mut out,
            line,
            open,
            mut trip,
            leg,
            head,
            asked,
        } = self;
        if open {
            out.lines.push(line);
        }
        if out.number.is_empty() {
            out.number = head;
        }
        if out.number.is_empty() {
            return Err(Error::NotInvoice);
        }
        if out.date.is_none() {
            out.date = day(&asked);
        }
        if leg != Leg::default() {
            trip.legs.push(leg);
        }
        if trip != Trip::default() {
            if out.kind == Kind::Unknown {
                let air = trip.legs.iter().any(|l| !l.carrier.is_empty());
                out.kind = if air { Kind::Air } else { Kind::Rail };
            }
            if out.kind == Kind::Rail && out.total.is_none() {
                out.total = trip.fare;
            }
            out.trip = Some(trip);
        }
        if out.kind == Kind::Unknown {
            out.kind = kind_of_number(&out.code);
        }
        out.red |= out.total.or(out.net).is_some_and(|t| t < 0);
        Ok(out)
    }
}

/// What the file says of itself or of its maker, and what stands elsewhere, too.
fn known_elsewhere(parent: &str, name: &str) -> bool {
    matches!(
        parent,
        "Header"
            | "EInvoice"
            | "eInvoice"
            | "Label"
            | "InherentLabel"
            | "UndefinedLabel"
            | "SellerAuthentication"
            | "TaxSupervisionInfo"
            | "TaxBureauSignature"
            | "Reference"
            | "context"
            | "entity"
            | "period"
            | "unit"
            | "E-commercePlatform"
            | "xbrl"
            | "SellerInformation"
            | "BuyerInformation"
            | "BasicInformation"
    ) || matches!(
        name,
        "TypeOfPassengerCertificate" | "PromptInformationArea" | "SettlementMethod"
    )
}

fn amount(text: &str) -> Result<Option<i64>, Error> {
    // No tax is written as ***.
    if text.starts_with('*') {
        return Ok(None);
    }
    fen(text).map(Some).ok_or(Error::Damaged)
}

pub(crate) fn time(text: &str) -> Option<Time> {
    let (hour, rest) = text.trim().split_once([':', '：'])?;
    let minute: String = rest.chars().take_while(char::is_ascii_digit).collect();
    Time::new(hour.trim().parse().ok()?, minute.parse().ok()?, 0, 0).ok()
}
