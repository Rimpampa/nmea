//! Fixed-point decimal values for NMEA measurement fields.
//!
//! NMEA 0183 numerical fields are plain decimal numbers. Storing and
//! manipulating them as binary floating point pulls in `dec2flt`, power-of-five
//! tables and formatting/arithmetic code that is large and unnecessary on
//! embedded targets.
//!
//! [`Decimal`] stores an [`i64`] mantissa scaled by 10<sup>9</sup>. Nine
//! fractional digits are enough to preserve every decimal field used by the
//! supported sentences, including the high-resolution `ddmm.mmmmmmm` and
//! `dddmm.mmmmmmm` coordinates emitted by modern receivers after conversion to
//! degrees. The largest NMEA values are far below the representable range:
//!
//! | Field family | NMEA range | Max scaled value |
//! |---|---|---|
//! | Latitude | 0..=90° | 90_000_000_000 |
//! | Longitude | 0..=180° | 180_000_000_000 |
//! | Altitude / geoid separation | roughly -10_000..=100_000 m | 100_000_000_000_000 |
//! | DOP (PDOP/HDOP/VDOP) | 0..=999.9 | 999_900_000_000 |
//! | Speed, course, heading, wind | 0..=999.9 | 999_900_000_000 |
//! | Depth / distance | 0..=9_999.9 | 9_999_900_000_000 |
//! | Temperature, pressure, humidity | roughly -100..=1_100 | 1_100_000_000_000 |
//!
//! The representable range of [`Decimal`] is approximately
//! -9_223_372_036.854_775_808..=9_223_372_036.854_775_807, so arithmetic on
//! parsed NMEA values cannot overflow.

use core::{
    fmt,
    ops::{Add, Div, Neg, Sub},
    str::FromStr,
};

/// Number of fractional decimal digits stored by [`Decimal`].
pub const FRACTIONAL_DIGITS: u32 = 9;
/// Multiplier that converts the integer representation into a [`Decimal`].
pub const SCALE: i64 = 1_000_000_000;

const SCALED_UNIT: u64 = SCALE as u64;

/// A signed fixed-point decimal number with nine fractional digits.
///
/// The value represented is `mantissa / 10^9`. The type deliberately does not
/// expose floating-point conversions, so using it cannot silently reintroduce
/// binary floating-point support code.
#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Decimal(i64);

/// Error returned when a string is not a valid plain decimal number.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParseDecimalError;

impl fmt::Display for ParseDecimalError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("invalid decimal number")
    }
}

impl core::error::Error for ParseDecimalError {}

impl Decimal {
    /// Zero.
    pub const ZERO: Self = Self(0);
    /// One.
    pub const ONE: Self = Self(SCALE);

    /// Creates a decimal from an already scaled mantissa.
    ///
    /// `Decimal::from_scaled(1_500_000_000)` represents `1.5`.
    pub const fn from_scaled(scaled: i64) -> Self {
        Self(scaled)
    }

    /// Returns the scaled integer representation.
    ///
    /// The returned value is the represented number multiplied by
    /// [`SCALE`].
    pub const fn scaled(self) -> i64 {
        self.0
    }

    /// Creates a decimal from a whole number, returning `None` on overflow.
    pub const fn from_integer(value: i64) -> Option<Self> {
        match value.checked_mul(SCALE) {
            Some(scaled) => Some(Self(scaled)),
            None => None,
        }
    }

    /// Returns `true` if the value is zero.
    pub const fn is_zero(self) -> bool {
        self.0 == 0
    }

    /// Returns `true` if the value is negative.
    pub const fn is_negative(self) -> bool {
        self.0 < 0
    }

    /// Returns the absolute value.
    pub const fn abs(self) -> Self {
        if self.0 < 0 { Self(-self.0) } else { self }
    }
}

impl FromStr for Decimal {
    type Err = ParseDecimalError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        let bytes = input.as_bytes();
        if bytes.is_empty() {
            return Err(ParseDecimalError);
        }

        let mut at = 0;
        let negative = match bytes[0] {
            b'-' => {
                at += 1;
                true
            }
            b'+' => {
                at += 1;
                false
            }
            _ => false,
        };

        let mut integer = 0u64;
        let mut seen_digit = false;
        while at < bytes.len() && bytes[at].is_ascii_digit() {
            integer = integer
                .checked_mul(10)
                .and_then(|value| value.checked_add(u64::from(bytes[at] - b'0')))
                .ok_or(ParseDecimalError)?;
            at += 1;
            seen_digit = true;
        }

        let mut fraction = 0u32;
        let mut fraction_digits = 0u32;
        let mut round_up = false;
        if at < bytes.len() && bytes[at] == b'.' {
            at += 1;
            while at < bytes.len() && bytes[at].is_ascii_digit() {
                let digit = u32::from(bytes[at] - b'0');
                if fraction_digits < FRACTIONAL_DIGITS {
                    fraction = fraction * 10 + digit;
                    fraction_digits += 1;
                } else if fraction_digits == FRACTIONAL_DIGITS {
                    // Round half away from zero using the first discarded digit.
                    round_up = digit >= 5;
                    fraction_digits += 1;
                }
                at += 1;
                seen_digit = true;
            }
        }

        if !seen_digit || at != bytes.len() {
            return Err(ParseDecimalError);
        }

        while fraction_digits < FRACTIONAL_DIGITS {
            fraction *= 10;
            fraction_digits += 1;
        }

        if round_up {
            fraction += 1;
            if fraction == SCALE as u32 {
                fraction = 0;
                integer = integer.checked_add(1).ok_or(ParseDecimalError)?;
            }
        }

        let scaled = integer
            .checked_mul(SCALED_UNIT)
            .and_then(|value| value.checked_add(u64::from(fraction)))
            .ok_or(ParseDecimalError)?;
        let scaled = i64::try_from(scaled).map_err(|_| ParseDecimalError)?;

        Ok(Self(if negative { -scaled } else { scaled }))
    }
}

impl fmt::Display for Decimal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write_decimal(f, self.0, false)
    }
}

impl fmt::Debug for Decimal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Match the `Debug` shape of floats closely (`1.0` rather than `1`), so
        // existing debug output and log formats remain readable.
        write_decimal(f, self.0, true)
    }
}

fn write_decimal(f: &mut fmt::Formatter<'_>, value: i64, force_fraction: bool) -> fmt::Result {
    let negative = value < 0;
    let magnitude = value.unsigned_abs();
    let integer = magnitude / SCALED_UNIT;
    let fraction = magnitude % SCALED_UNIT;

    if negative {
        f.write_str("-")?;
    }
    write!(f, "{integer}")?;

    if fraction != 0 || force_fraction {
        let mut digits = [b'0'; FRACTIONAL_DIGITS as usize];
        let mut rest = fraction;
        for digit in digits.iter_mut().rev() {
            *digit = b'0' + (rest % 10) as u8;
            rest /= 10;
        }

        let mut len = digits.len();
        while len > 1 && digits[len - 1] == b'0' {
            len -= 1;
        }

        f.write_str(".")?;
        // The buffer only contains ASCII digits.
        let text = core::str::from_utf8(&digits[..len]).map_err(|_| fmt::Error)?;
        f.write_str(text)?;
    }

    Ok(())
}

impl Add for Decimal {
    type Output = Self;

    fn add(self, rhs: Self) -> Self::Output {
        Self(self.0 + rhs.0)
    }
}

impl Sub for Decimal {
    type Output = Self;

    fn sub(self, rhs: Self) -> Self::Output {
        Self(self.0 - rhs.0)
    }
}

impl Neg for Decimal {
    type Output = Self;

    fn neg(self) -> Self::Output {
        Self(-self.0)
    }
}

impl Div for Decimal {
    type Output = Self;

    /// Divides two decimals, rounding half away from zero to nine fractional
    /// digits.
    fn div(self, rhs: Self) -> Self::Output {
        assert!(rhs.0 != 0, "division by zero");
        let numerator = i128::from(self.0) * i128::from(SCALE);
        let denominator = i128::from(rhs.0);
        Self(div_round(numerator, denominator) as i64)
    }
}

fn div_round(numerator: i128, denominator: i128) -> i128 {
    let negative = (numerator < 0) ^ (denominator < 0);
    let numerator = numerator.unsigned_abs();
    let denominator = denominator.unsigned_abs();
    let quotient = (numerator + denominator / 2) / denominator;
    let quotient = quotient as i128;
    if negative { -quotient } else { quotient }
}

/// Parses a complete plain decimal number, as used by NMEA fields.
pub(crate) fn parse_decimal(input: &str) -> Result<Decimal, &'static str> {
    input.parse().map_err(|_| "invalid decimal number")
}

/// Parses one comma-delimited NMEA field as a [`Decimal`].
pub(crate) fn decimal(input: &str) -> nom::IResult<&str, Decimal> {
    let end = input
        .as_bytes()
        .iter()
        .position(|byte| *byte == b',')
        .unwrap_or(input.len());
    let (field, rest) = input.split_at(end);
    match parse_decimal(field) {
        Ok(value) => Ok((rest, value)),
        Err(_) => Err(nom::Err::Error(nom::error::Error::new(
            input,
            nom::error::ErrorKind::Float,
        ))),
    }
}

#[cfg(feature = "serde")]
impl serde::Serialize for Decimal {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use core::fmt::Write as _;

        let mut buffer = heapless::String::<24>::new();
        write!(&mut buffer, "{}", self).map_err(serde::ser::Error::custom)?;
        serializer.serialize_str(&buffer)
    }
}

#[cfg(feature = "serde")]
impl<'de> serde::Deserialize<'de> for Decimal {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        use serde::de::Visitor;

        struct DecimalVisitor;

        impl Visitor<'_> for DecimalVisitor {
            type Value = Decimal;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a decimal number encoded as a string")
            }

            fn visit_str<E>(self, value: &str) -> Result<Self::Value, E>
            where
                E: serde::de::Error,
            {
                value.parse().map_err(E::custom)
            }
        }

        deserializer.deserialize_str(DecimalVisitor)
    }
}

#[cfg(feature = "defmt")]
impl defmt::Format for Decimal {
    fn format(&self, formatter: defmt::Formatter<'_>) {
        use core::fmt::Write as _;

        let mut buffer = heapless::String::<24>::new();
        let _ = write!(&mut buffer, "{}", self);
        defmt::write!(formatter, "{=str}", buffer.as_str());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_plain_decimals() {
        assert_eq!("12.5".parse(), Ok(Decimal::from_scaled(12_500_000_000)));
        assert_eq!("+12.5".parse(), Ok(Decimal::from_scaled(12_500_000_000)));
        assert_eq!("-12.5".parse(), Ok(Decimal::from_scaled(-12_500_000_000)));
        assert_eq!(".5".parse(), Ok(Decimal::from_scaled(500_000_000)));
        assert_eq!("12.".parse(), Ok(Decimal::from_scaled(12_000_000_000)));
        assert_eq!("0".parse(), Ok(Decimal::ZERO));
        assert_eq!("-0".parse(), Ok(Decimal::ZERO));
    }

    #[test]
    fn rejects_malformed_decimals() {
        for input in ["", "-", "+", ".", "1.2.3", "1e3", "12x", "--1", "1,"] {
            assert!(input.parse::<Decimal>().is_err(), "accepted {input:?}");
        }
    }

    #[test]
    fn rounds_beyond_nine_fractional_digits() {
        assert_eq!(
            "1.1234567894".parse(),
            Ok(Decimal::from_scaled(1_123_456_789))
        );
        assert_eq!(
            "1.1234567895".parse(),
            Ok(Decimal::from_scaled(1_123_456_790))
        );
        assert_eq!(
            "1.9999999996".parse(),
            Ok(Decimal::from_scaled(2_000_000_000))
        );
    }

    #[test]
    fn display_and_debug() {
        assert_eq!(Decimal::from_scaled(1_500_000_000).to_string(), "1.5");
        assert_eq!(Decimal::from_scaled(-1_500_000_000).to_string(), "-1.5");
        assert_eq!(Decimal::from_scaled(1_000_000_000).to_string(), "1");
        assert_eq!(format!("{:?}", Decimal::from_scaled(1_000_000_000)), "1.0");
        assert_eq!(format!("{:?}", Decimal::from_scaled(-500_000_000)), "-0.5");
    }

    #[test]
    fn arithmetic_is_exact() {
        let one_and_a_half = Decimal::from_scaled(1_500_000_000);
        let two_and_a_quarter = Decimal::from_scaled(2_250_000_000);
        assert_eq!(
            one_and_a_half + two_and_a_quarter,
            Decimal::from_scaled(3_750_000_000)
        );
        assert_eq!(
            two_and_a_quarter - one_and_a_half,
            Decimal::from_scaled(750_000_000)
        );
        assert_eq!(-one_and_a_half, Decimal::from_scaled(-1_500_000_000));

        let kph = Decimal::from_scaled(10_200_000_000);
        let knots = kph / Decimal::from_scaled(1_852_000_000);
        assert_eq!(knots, Decimal::from_scaled(5_507_559_395));
    }
}
