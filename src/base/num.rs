//! Checked integer helpers that report failures as Comfort errors.
use super::{ComfortError, ComfortResult};

macro_rules! checked {
    ($name:ident, $method:ident, $message:literal) => {
        pub fn $name(a: u64, b: u64) -> ComfortResult<u64> {
            a.$method(b)
                .ok_or_else(|| ComfortError::limit_exceeded($message))
        }
    };
}
checked!(add, checked_add, "integer overflow");
checked!(sub, checked_sub, "insufficient amount");
checked!(mul, checked_mul, "integer overflow");

/// Lossless integer conversion.
pub fn convert<T, U: TryFrom<T>>(value: T) -> ComfortResult<U> {
    U::try_from(value).map_err(|_| ComfortError::validation("integer out of range"))
}

/// `value * numerator / denominator`, rounded down, without intermediate overflow.
pub fn scale(value: u64, numerator: u64, denominator: u64) -> ComfortResult<u64> {
    if denominator == 0 {
        return Err(ComfortError::validation("zero denominator"));
    }
    convert(u128::from(value) * u128::from(numerator) / u128::from(denominator))
}

/// 64-bit FNV-1a. Stable across platforms. Not suitable for security.
pub fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn arithmetic_never_wraps() {
        assert!(add(u64::MAX, 1).is_err());
        assert!(sub(1, 2).is_err());
        assert!(convert::<_, u8>(256u32).is_err());
        assert_eq!(scale(u64::MAX, 3, 3).unwrap(), u64::MAX);
        assert!(scale(u64::MAX, 2, 1).is_err());
        assert!(scale(1, 1, 0).is_err());
        assert_eq!(fnv1a(b"a"), 0xaf63_dc4c_8601_ec8c);
    }
}
