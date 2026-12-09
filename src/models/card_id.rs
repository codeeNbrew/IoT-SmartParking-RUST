pub fn normalize_card_id(raw: &str) -> Option<String> {
    let cleaned: String = raw
        .chars()
        .filter(|c| !matches!(c, ' ' | ':' | '-'))
        .collect::<String>()
        .to_ascii_uppercase();

    let is_valid = !cleaned.is_empty()
        && cleaned.len().is_multiple_of(2)
        && cleaned.chars().all(|c| c.is_ascii_hexdigit());

    is_valid.then_some(cleaned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uppercases_hex() {
        assert_eq!(normalize_card_id("a1b2c3d4").as_deref(), Some("A1B2C3D4"));
    }

    #[test]
    fn removes_separators_and_spaces() {
        assert_eq!(
            normalize_card_id(" a1:b2-c3 d4 ").as_deref(),
            Some("A1B2C3D4")
        );
    }

    #[test]
    fn rejects_empty() {
        assert_eq!(normalize_card_id("  "), None);
    }

    #[test]
    fn rejects_non_hex() {
        assert_eq!(normalize_card_id("A1B2C3G4"), None);
    }

    #[test]
    fn rejects_odd_length() {
        assert_eq!(normalize_card_id("A1B2C"), None);
    }
}
