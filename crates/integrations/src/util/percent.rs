/// `text` with every `%XX` escape decoded, as in a `file://` URI. An escape
/// that is not two hex digits stays as it is.
pub fn decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        let escaped = bytes
            .get(index + 1..index + 3)
            .filter(|hex| bytes[index] == b'%' && hex.iter().all(u8::is_ascii_hexdigit))
            .and_then(|hex| std::str::from_utf8(hex).ok())
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        match escaped {
            Some(byte) => {
                out.push(byte);
                index += 3;
            }
            None => {
                out.push(bytes[index]);
                index += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_decode_and_stray_percents_stay() {
        assert_eq!(decode("/Music/My%20Song%2B.png"), "/Music/My Song+.png");
        assert_eq!(decode("100%"), "100%");
        assert_eq!(decode("a%+1b"), "a%+1b");
        assert_eq!(decode("%20"), " ");
    }
}
