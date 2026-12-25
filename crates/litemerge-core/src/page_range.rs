use std::collections::HashSet;

fn parse_positive_u32(token: &str) -> Result<u32, String> {
    if token.is_empty() || !token.bytes().all(|b| b.is_ascii_digit()) {
        return Err(format!("Invalid page number '{token}'."));
    }
    let num: u32 = token
        .parse()
        .map_err(|_| format!("Invalid page number '{token}'."))?;
    if num == 0 {
        return Err("Page numbers start at 1 (0 is not valid).".to_string());
    }
    Ok(num)
}

fn parse_token_bounds(raw_token: &str, max_page: u32) -> Result<(u32, u32), String> {
    let token = raw_token.trim();
    if token.is_empty() {
        return Err("Empty entry in page range (check for extra commas).".to_string());
    }

    if let Some((left, right)) = token.split_once('-') {
        if right.contains('-') {
            return Err(format!("Invalid range '{token}'. Use 'start-end'."));
        }
        let start = parse_positive_u32(left.trim())?;
        let end = parse_positive_u32(right.trim())?;
        if start > end {
            return Err(format!("Invalid range '{token}': start exceeds end."));
        }
        if end > max_page {
            return Err(format!(
                "Page {end} exceeds document page count ({max_page})."
            ));
        }
        Ok((start, end))
    } else {
        let page = parse_positive_u32(token)?;
        if page > max_page {
            return Err(format!(
                "Page {page} exceeds document page count ({max_page})."
            ));
        }
        Ok((page, page))
    }
}

/// Parses a 1-based page range specification (e.g. `"1-3,5"`) into unique page numbers
/// preserving first-seen order. Empty/whitespace returns all pages `1..=total_pages`.
pub fn parse_page_range(spec: &str, total_pages: u32) -> Result<Vec<u32>, String> {
    if total_pages == 0 {
        return Err("Document has no pages.".to_string());
    }

    let trimmed = spec.trim();
    if trimmed.is_empty() {
        return Ok((1..=total_pages).collect());
    }

    let mut seen = HashSet::new();
    let mut pages = Vec::new();
    for raw_token in trimmed.split(',') {
        let (start, end) = parse_token_bounds(raw_token, total_pages)?;
        for page in start..=end {
            if seen.insert(page) {
                pages.push(page);
            }
        }
    }

    if pages.is_empty() {
        return Err("Page range did not select any pages.".to_string());
    }

    Ok(pages)
}

/// Validates page range syntax without expanding large ranges when `known_total` is `None`.
pub fn validate_page_range_syntax(spec: &str, known_total: Option<u32>) -> Result<(), String> {
    let trimmed = spec.trim();
    if trimmed.is_empty() {
        return Ok(());
    }

    if let Some(total) = known_total {
        return parse_page_range(trimmed, total).map(|_| ());
    }

    for raw_token in trimmed.split(',') {
        parse_token_bounds(raw_token, u32::MAX)?;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_page_range_valid() {
        assert_eq!(parse_page_range("", 5).unwrap(), vec![1, 2, 3, 4, 5]);
        assert_eq!(parse_page_range("   ", 3).unwrap(), vec![1, 2, 3]);
        assert_eq!(parse_page_range("1", 5).unwrap(), vec![1]);
        assert_eq!(parse_page_range("5", 5).unwrap(), vec![5]);
        assert_eq!(parse_page_range("1-3", 5).unwrap(), vec![1, 2, 3]);
        assert_eq!(parse_page_range("1-3, 5", 5).unwrap(), vec![1, 2, 3, 5]);
        assert_eq!(parse_page_range("4, 1-2", 5).unwrap(), vec![4, 1, 2]);
        assert_eq!(parse_page_range("1-3, 2-4", 5).unwrap(), vec![1, 2, 3, 4]);
        assert_eq!(parse_page_range("3, 1, 3", 5).unwrap(), vec![3, 1]);
    }

    #[test]
    fn test_parse_page_range_invalid() {
        for bad in [
            "0", "0-2", "3-1", "1-6", "abc", "1,,2", ",1", "1,", "-3", "1-", "1-2-3",
        ] {
            assert!(
                parse_page_range(bad, 5).is_err(),
                "expected error for '{bad}'"
            );
        }
        assert!(parse_page_range("1", 0).is_err());
    }

    #[test]
    fn test_validate_page_range_syntax_without_total() {
        assert!(validate_page_range_syntax("", None).is_ok());
        assert!(validate_page_range_syntax("1-3,5", None).is_ok());
        assert!(validate_page_range_syntax("1-1000000", None).is_ok());
        assert!(validate_page_range_syntax("0", None).is_err());
        assert!(validate_page_range_syntax("5-2", None).is_err());
        assert!(validate_page_range_syntax("abc", None).is_err());
        assert!(validate_page_range_syntax("1-6", Some(5)).is_err());
        assert!(validate_page_range_syntax("1-5", Some(5)).is_ok());
    }
}
