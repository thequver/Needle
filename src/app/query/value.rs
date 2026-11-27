#[derive(Debug, Clone, Copy)]
pub(super) enum Cmp {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}
#[derive(Debug)]
pub(super) enum Numeric<T> {
    Compare(Cmp, T),
    Range(Option<T>, Option<T>),
    Outside(T, T),
}
impl<T: Ord> Numeric<T> {
    pub(super) fn test(&self, value: T) -> bool {
        match self {
            Self::Outside(lo, hi) => value < *lo || value > *hi,
            Self::Compare(c, n) => match c {
                Cmp::Eq => value == *n,
                Cmp::Ne => value != *n,
                Cmp::Lt => value < *n,
                Cmp::Le => value <= *n,
                Cmp::Gt => value > *n,
                Cmp::Ge => value >= *n,
            },
            Self::Range(lo, hi) => {
                lo.as_ref().is_none_or(|n| value >= *n) && hi.as_ref().is_none_or(|n| value <= *n)
            }
        }
    }
}
pub(super) fn comparison(s: &str) -> (Cmp, &str) {
    for (prefix, cmp) in [
        ("!=", Cmp::Ne),
        (">=", Cmp::Ge),
        ("<=", Cmp::Le),
        ("==", Cmp::Eq),
        (">", Cmp::Gt),
        ("<", Cmp::Lt),
        ("=", Cmp::Eq),
    ] {
        if let Some(v) = s.strip_prefix(prefix) {
            return (cmp, v);
        }
    }
    (Cmp::Eq, s)
}
pub(super) fn numeric<T: Ord>(
    s: &str,
    parse: impl Fn(&str) -> Result<T, String>,
) -> Result<Numeric<T>, String> {
    if s.starts_with('-') {
        return Err("Numeric values cannot be negative".into());
    }
    if let Some((lo, hi)) = s.split_once("..").or_else(|| s.split_once('-')) {
        let lo = if lo.is_empty() {
            None
        } else {
            Some(parse(lo)?)
        };
        let hi = if hi.is_empty() {
            None
        } else {
            Some(parse(hi)?)
        };
        if lo.is_none() && hi.is_none() {
            return Err("Range requires at least one endpoint".into());
        }
        if lo.as_ref().zip(hi.as_ref()).is_some_and(|(a, b)| a > b) {
            return Err("Range start exceeds end".into());
        }
        return Ok(Numeric::Range(lo, hi));
    }
    let (cmp, value) = comparison(s);
    Ok(Numeric::Compare(cmp, parse(value)?))
}
pub(super) fn parse_size(s: &str) -> Result<u64, String> {
    let end = s
        .find(|c: char| !c.is_ascii_digit() && c != '.')
        .unwrap_or(s.len());
    let (whole, fraction) = s[..end].split_once('.').unwrap_or((&s[..end], ""));
    let n = whole
        .parse::<u64>()
        .map_err(|_| "size: expects a nonnegative number, e.g. size:>1.5MiB")?;
    if fraction.len() > 9 || !fraction.bytes().all(|c| c.is_ascii_digit()) {
        return Err("Invalid size fraction".into());
    }
    let factor: u64 = match s[end..].to_ascii_lowercase().as_str() {
        "" | "b" => 1,
        "k" | "kb" | "kib" => 1 << 10,
        "m" | "mb" | "mib" => 1 << 20,
        "g" | "gb" | "gib" => 1 << 30,
        "t" | "tb" | "tib" => 1 << 40,
        _ => return Err("Unknown size unit".into()),
    };
    let frac = if fraction.is_empty() {
        0
    } else {
        ((fraction.parse::<u64>().map_err(|_| "Invalid fraction")? as u128 * factor as u128)
            / 10u128.pow(fraction.len() as u32)) as u64
    };
    n.checked_mul(factor)
        .and_then(|n| n.checked_add(frac))
        .ok_or_else(|| "Size overflow".into())
}

pub(super) fn size_numeric(s: &str) -> Result<Numeric<u64>, String> {
    if s.contains("..") || s.contains('-') || s.starts_with(['<', '>', '=']) || s.starts_with("!=")
    {
        return numeric(s, parse_size);
    }
    let (negative, value) = s.strip_prefix('!').map_or((false, s), |s| (true, s));
    let low = parse_size(value)?;
    let unit_start = value
        .find(|c: char| !c.is_ascii_digit() && c != '.')
        .unwrap_or(value.len());
    let unit = &value[unit_start..];
    let factor = parse_size(&format!("1{unit}"))?;
    let precision = value[..unit_start]
        .split_once('.')
        .map_or(0, |(_, f)| f.len());
    let step = factor
        .checked_div(
            10u64
                .checked_pow(precision as u32)
                .ok_or("Size precision overflow")?,
        )
        .unwrap_or(0)
        .max(1);
    let high = low.saturating_add(step - 1);
    Ok(if negative {
        Numeric::Outside(low, high)
    } else {
        Numeric::Range(Some(low), Some(high))
    })
}
