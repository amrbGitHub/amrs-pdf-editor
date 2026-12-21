//! Minimal DER encoding/decoding: just what CMS signatures and X.509
//! certificates need.

pub(crate) const SEQ: u8 = 0x30;
pub(crate) const SET: u8 = 0x31;
pub(crate) const INT: u8 = 0x02;
pub(crate) const OCTETS: u8 = 0x04;
pub(crate) const NULL: u8 = 0x05;
pub(crate) const OID: u8 = 0x06;
pub(crate) const BITS: u8 = 0x03;
pub(crate) const UTF8: u8 = 0x0c;
pub(crate) const IA5: u8 = 0x16;
pub(crate) const UTCTIME: u8 = 0x17;
pub(crate) const GENTIME: u8 = 0x18;

pub(crate) fn tlv(tag: u8, content: &[u8]) -> Vec<u8> {
    let mut out = vec![tag];
    let n = content.len();
    if n < 0x80 {
        out.push(n as u8);
    } else {
        let bytes: Vec<u8> = n.to_be_bytes().iter().copied().skip_while(|b| *b == 0).collect();
        out.push(0x80 | bytes.len() as u8);
        out.extend(bytes);
    }
    out.extend_from_slice(content);
    out
}

pub(crate) fn seq(parts: &[Vec<u8>]) -> Vec<u8> {
    tlv(SEQ, &parts.concat())
}

/// A DER SET OF: elements sorted by their encoding, as DER requires.
pub(crate) fn set(parts: &[Vec<u8>]) -> Vec<u8> {
    let mut p = parts.to_vec();
    p.sort();
    tlv(SET, &p.concat())
}

pub(crate) fn int_bytes(be: &[u8]) -> Vec<u8> {
    let mut v: Vec<u8> = be.iter().copied().skip_while(|b| *b == 0).collect();
    if v.is_empty() || v[0] & 0x80 != 0 {
        v.insert(0, 0);
    }
    tlv(INT, &v)
}

pub(crate) fn int(n: u64) -> Vec<u8> {
    int_bytes(&n.to_be_bytes())
}

pub(crate) fn oid(dotted: &str) -> Vec<u8> {
    let parts: Vec<u64> = dotted.split('.').map(|p| p.parse().unwrap()).collect();
    let mut body = vec![(parts[0] * 40 + parts[1]) as u8];
    for &p in &parts[2..] {
        let mut stack = vec![(p & 0x7f) as u8];
        let mut v = p >> 7;
        while v > 0 {
            stack.push(((v & 0x7f) as u8) | 0x80);
            v >>= 7;
        }
        body.extend(stack.iter().rev());
    }
    tlv(OID, &body)
}

/// Context-specific constructed tag `[n]`.
pub(crate) fn ctx(n: u8, content: &[u8]) -> Vec<u8> {
    tlv(0xa0 | n, content)
}

pub(crate) fn utc_time(secs: i64) -> Vec<u8> {
    let (y, m, d, hh, mm, ss) = crate::util::civil(secs);
    if (1950..2050).contains(&y) {
        tlv(UTCTIME, format!("{:02}{m:02}{d:02}{hh:02}{mm:02}{ss:02}Z", y % 100).as_bytes())
    } else {
        tlv(GENTIME, format!("{y:04}{m:02}{d:02}{hh:02}{mm:02}{ss:02}Z").as_bytes())
    }
}

/// One decoded element.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Tlv<'a> {
    pub tag: u8,
    pub content: &'a [u8],
    /// The whole encoding including tag and length.
    pub raw: &'a [u8],
}

/// Read one element from the start of `data`.
pub(crate) fn read(data: &[u8]) -> Option<(Tlv<'_>, &[u8])> {
    let tag = *data.first()?;
    let first = *data.get(1)? as usize;
    let (len, hdr) = if first < 0x80 {
        (first, 2)
    } else {
        let n = first & 0x7f;
        if n == 0 || n > 4 {
            return None;
        }
        let mut len = 0usize;
        for i in 0..n {
            len = (len << 8) | *data.get(2 + i)? as usize;
        }
        (len, 2 + n)
    };
    let end = hdr.checked_add(len)?;
    if end > data.len() {
        return None;
    }
    Some((Tlv { tag, content: &data[hdr..end], raw: &data[..end] }, &data[end..]))
}

/// All child elements of a constructed element's content.
pub(crate) fn children(mut data: &[u8]) -> Vec<Tlv<'_>> {
    let mut out = Vec::new();
    while let Some((t, rest)) = read(data) {
        out.push(t);
        data = rest;
    }
    out
}

pub(crate) fn oid_to_string(content: &[u8]) -> String {
    if content.is_empty() {
        return String::new();
    }
    let mut parts = vec![(content[0] / 40) as u64, (content[0] % 40) as u64];
    let mut v = 0u64;
    for &b in &content[1..] {
        v = (v << 7) | (b & 0x7f) as u64;
        if b & 0x80 == 0 {
            parts.push(v);
            v = 0;
        }
    }
    parts.iter().map(|p| p.to_string()).collect::<Vec<_>>().join(".")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oid_roundtrip() {
        for o in ["1.2.840.113549.1.7.2", "2.16.840.1.101.3.4.2.1", "2.5.4.3"] {
            let enc = oid(o);
            let (t, _) = read(&enc).unwrap();
            assert_eq!(oid_to_string(t.content), o);
        }
    }

    #[test]
    fn long_lengths() {
        let big = vec![7u8; 300];
        let enc = tlv(OCTETS, &big);
        let (t, rest) = read(&enc).unwrap();
        assert_eq!(t.content.len(), 300);
        assert!(rest.is_empty());
    }
}
