use std::fmt;

macro_rules! faults {
    ($($(#[$doc:meta])* $variant:ident = $name:literal,)*) => {
        /// Why a value is refused or a calculation has no result.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Fault {
            $($(#[$doc])* $variant,)*
        }

        impl Fault {
            /// The name a refusal or a stopped run carries.
            #[must_use]
            pub fn name(self) -> &'static str {
                match self {
                    $(Fault::$variant => $name,)*
                }
            }
        }
    };
}

faults! {
    /// CAN-1.
    InvalidUtf8 = "invalid_utf8",
    /// CAN-1.
    ByteOrderMark = "byte_order_mark",
    /// CAN-2.
    Syntax = "syntax",
    /// CAN-3.
    DuplicateName = "duplicate_name",
    /// CAN-4.
    LoneSurrogate = "lone_surrogate",
    /// CAN-5.
    NumberForm = "number_form",
    /// CAN-6.
    NumberRange = "number_range",
    /// CAN-7.
    Depth = "depth",
    /// CAN-13.
    NotCanonical = "not_canonical",
    /// CAN-20.
    UnknownTag = "unknown_tag",
    /// CAN-20 and CAN-28.
    TagShape = "tag_shape",
    /// CAN-21.
    FieldName = "field_name",
    /// CAN-22.
    DecimalForm = "decimal_form",
    /// CAN-23.
    DecimalScale = "decimal_scale",
    /// CAN-23.
    DecimalRange = "decimal_range",
    /// CAN-24.
    MoneyScale = "money_scale",
    /// CAN-25.
    Currency = "currency",
    /// CAN-26.
    Date = "date",
    /// CAN-26.
    Month = "month",
    /// CAN-27.
    Origin = "origin",
    /// CAN-32.
    NotWhole = "not_whole",
    /// CAN-33.
    ReservedName = "reserved_name",
    /// CAN-42.
    Digest = "digest",
    /// IR-82: the type cannot hold the exact result.
    Overflow = "overflow",
    /// IR-82.
    DivisionByZero = "division_by_zero",
    /// IR-82.
    CurrencyMismatch = "currency_mismatch",
    /// IR-82: the sum of no amounts has no currency.
    EmptySum = "empty_sum",
    /// A date before the year 1 or after the year 9999.
    DateRange = "date_range",
    /// The bounds of a slice are negative or in the wrong order.
    SliceRange = "slice_range",
    /// IR-80 and IR-83: the operation has no meaning for these types.
    TypeError = "type_error",
    /// IR-22: the record has no such field.
    UnknownRecordField = "unknown_record_field",
    /// IR-100: model output that nobody has accepted.
    NotAccepted = "not_accepted",
}

impl fmt::Display for Fault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

impl std::error::Error for Fault {}
