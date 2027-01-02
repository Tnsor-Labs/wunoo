//! How the nodes of the board write, see `board.rs`. Only to be read from strangers, so it believes nothing.

#[derive(Debug, Clone, PartialEq)]
pub enum B<'a> {
    Int(i64),
    Text(&'a [u8]),
    List(Vec<B<'a>>),
    Map(Vec<(&'a [u8], B<'a>)>),
}

impl<'a> B<'a> {
    /// All of it, or nothing.
    pub fn read(b: &'a [u8]) -> Option<Self> {
        let (v, rest) = value(b, 6)?;
        rest.is_empty().then_some(v)
    }

    pub fn get(&self, key: &str) -> Option<&Self> {
        let Self::Map(m) = self else { return None };
        m.iter().find(|(k, _)| *k == key.as_bytes()).map(|(_, v)| v)
    }

    pub fn text(&self, key: &str) -> Option<&'a [u8]> {
        if let Self::Text(t) = self.get(key)? { Some(t) } else { None }
    }

    pub fn int(&self, key: &str) -> Option<i64> {
        if let Self::Int(n) = self.get(key)? { Some(*n) } else { None }
    }
}

fn value(b: &[u8], deep: u8) -> Option<(B<'_>, &[u8])> {
    let deep = deep.checked_sub(1)?;
    match b.first()? {
        b'i' => {
            let end = b.iter().take(22).position(|c| *c == b'e')?;
            Some((B::Int(std::str::from_utf8(&b[1..end]).ok()?.parse().ok()?), &b[end + 1..]))
        }
        b'l' => {
            let (mut all, mut rest) = (vec![], &b[1..]);
            while *rest.first()? != b'e' {
                let (v, r) = value(rest, deep)?;
                all.push(v);
                rest = r;
            }
            Some((B::List(all), &rest[1..]))
        }
        b'd' => {
            let (mut all, mut rest) = (vec![], &b[1..]);
            while *rest.first()? != b'e' {
                let (k, r) = text(rest)?;
                let (v, r) = value(r, deep)?;
                all.push((k, v));
                rest = r;
            }
            Some((B::Map(all), &rest[1..]))
        }
        _ => text(b).map(|(t, r)| (B::Text(t), r)),
    }
}

fn text(b: &[u8]) -> Option<(&[u8], &[u8])> {
    let colon = b.iter().take(6).position(|c| *c == b':')?;
    let long: usize = std::str::from_utf8(&b[..colon]).ok()?.parse().ok()?;
    b[colon + 1..].split_at_checked(long)
}

/// A text, as it is written.
pub fn put(to: &mut Vec<u8>, t: impl AsRef<[u8]>) {
    let t = t.as_ref();
    to.extend(format!("{}:", t.len()).bytes());
    to.extend(t);
}

pub fn put_int(to: &mut Vec<u8>, n: i64) {
    to.extend(format!("i{n}e").bytes());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_it_should_and_nothing_else() {
        let v = B::read(b"d1:ali-3e2:xye1:rd2:id3:abcee").unwrap();
        assert_eq!(v.get("a"), Some(&B::List(vec![B::Int(-3), B::Text(b"xy")])));
        assert_eq!(v.get("r").unwrap().text("id"), Some(&b"abc"[..]));
        for bad in ["", "d", "d1:a", "i12", "ie", "5:abc", "l", "99999999999:x", "-1:x", "i1ei2e", "llllllllllleeeeeeeeeee", "di1e1:ae", "d1:a1:b"] {
            assert_eq!(B::read(bad.as_bytes()), None, "{bad}");
        }
    }
}
