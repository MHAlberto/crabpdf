//! Validated page selection, canonical ranges, odd/even subsets, and reverse order.
use super::settings::{PageSelection, PageSubset};

pub const MAX_PRINT_PAGES: usize = 50_000;

/// Canonical 1-based range string kept compatible with CrabPDF's existing print contract.
pub fn pages(input: &str, total: usize) -> Result<String, &'static str> {
    if total == 0 {
        return Err("El documento no tiene páginas para imprimir.");
    }
    let input = input.trim();
    if input.is_empty() {
        return Ok(if total == 1 {
            "1".into()
        } else {
            format!("1-{total}")
        });
    }
    if input.len() > 1024 {
        return Err("El rango es demasiado largo.");
    }
    let page = |value: &str| {
        value
            .trim()
            .parse::<usize>()
            .ok()
            .filter(|p| (1..=total).contains(p))
            .ok_or("Indica páginas válidas, por ejemplo 2,4-7.")
    };
    let mut ranges = Vec::new();
    for part in input.split(',') {
        let (begin, end) = match part.split_once('-') {
            Some((begin, end)) => (page(begin)?, page(end)?),
            None => {
                let page = page(part)?;
                (page, page)
            }
        };
        if end < begin {
            return Err("El inicio de un rango debe preceder a su final.");
        }
        ranges.push((begin, end));
    }
    ranges.sort_unstable();
    let mut merged: Vec<(usize, usize)> = Vec::new();
    for (begin, end) in ranges {
        if let Some(last) = merged.last_mut()
            && begin <= last.1.saturating_add(1)
        {
            last.1 = last.1.max(end);
        } else {
            merged.push((begin, end));
        }
    }
    Ok(merged
        .into_iter()
        .map(|(begin, end)| {
            if begin == end {
                begin.to_string()
            } else {
                format!("{begin}-{end}")
            }
        })
        .collect::<Vec<_>>()
        .join(","))
}

/// Resolves selected pages into an exact, validated sequence of 0-based page indices.
pub fn resolve_pages(
    selection: &PageSelection,
    subset: PageSubset,
    reverse: bool,
    current_page_zero_based: usize,
    total_pages: usize,
) -> Result<Vec<usize>, &'static str> {
    if total_pages == 0 {
        return Err("El documento no tiene páginas para imprimir.");
    }
    if total_pages > MAX_PRINT_PAGES {
        return Err("El documento supera el límite de 50 000 páginas por trabajo.");
    }

    let mut indices: Vec<usize> = match selection {
        PageSelection::All => (0..total_pages).collect(),
        PageSelection::Current => {
            if current_page_zero_based >= total_pages {
                return Err("La página actual está fuera de rango.");
            }
            vec![current_page_zero_based]
        }
        PageSelection::SelectedRegion { page, bounds } => {
            if *page >= total_pages {
                return Err("La página de la región seleccionada está fuera de rango.");
            }
            if ![bounds.left, bounds.top, bounds.right, bounds.bottom]
                .iter()
                .all(|v| v.is_finite() && (0.0..=1.0).contains(v))
                || bounds.right <= bounds.left
                || bounds.bottom <= bounds.top
            {
                return Err("La región seleccionada no tiene dimensiones válidas.");
            }
            vec![*page]
        }
        PageSelection::Custom(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                return Err("Indica un rango de páginas.");
            }
            let canonical = pages(trimmed, total_pages)?;
            let mut list = Vec::new();
            for part in canonical.split(',') {
                match part.split_once('-') {
                    Some((start, end)) => {
                        let first = start.parse::<usize>().map_err(|_| "Rango inválido.")?;
                        let last = end.parse::<usize>().map_err(|_| "Rango inválido.")?;
                        if list.len().saturating_add(last - first + 1) > MAX_PRINT_PAGES {
                            return Err("La selección excede el límite de páginas.");
                        }
                        list.extend((first - 1)..last);
                    }
                    None => {
                        let single = part.parse::<usize>().map_err(|_| "Rango inválido.")?;
                        list.push(single - 1);
                    }
                }
            }
            list
        }
    };

    match subset {
        PageSubset::All => {}
        PageSubset::Odd => {
            // 1-based odd pages have even 0-based indices (0 -> page 1, 2 -> page 3).
            indices.retain(|&idx| idx % 2 == 0);
        }
        PageSubset::Even => {
            // 1-based even pages have odd 0-based indices (1 -> page 2, 3 -> page 4).
            indices.retain(|&idx| idx % 2 == 1);
        }
    }

    if indices.is_empty() {
        return Err("Ninguna página coincide con la selección y el filtro elegidos.");
    }

    if reverse {
        indices.reverse();
    }

    Ok(indices)
}

/// Formats a list of 0-based page indices as compact 1-based ranges for UI display.
pub fn format_page_summary(pages_zero_based: &[usize]) -> String {
    if pages_zero_based.is_empty() {
        return String::new();
    }
    let mut parts = Vec::new();
    let mut i = 0;
    while i < pages_zero_based.len() {
        let start = pages_zero_based[i] + 1;
        let mut end = start;
        while i + 1 < pages_zero_based.len() && pages_zero_based[i + 1] + 1 == end + 1 {
            i += 1;
            end = pages_zero_based[i] + 1;
        }
        if start == end {
            parts.push(start.to_string());
        } else {
            parts.push(format!("{start}-{end}"));
        }
        i += 1;
    }
    parts.join(",")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn physical_page_ranges_are_canonical_and_never_silently_clamped() {
        assert_eq!(pages("9,4-6,2,3,5-6", 12).unwrap(), "2-6,9");
        assert_eq!(pages("", 12).unwrap(), "1-12");
        assert_eq!(pages("", 1).unwrap(), "1");
        for invalid in ["0", "13", "3-2", "9-", "2-4-6", "3,"] {
            assert!(pages(invalid, 12).is_err(), "{invalid}");
        }
    }

    #[test]
    fn subsets_and_reverse_preserve_exact_physical_pages() {
        let odd = resolve_pages(&PageSelection::All, PageSubset::Odd, false, 0, 6).unwrap();
        assert_eq!(odd, vec![0, 2, 4]);
        let even_rev = resolve_pages(&PageSelection::All, PageSubset::Even, true, 0, 6).unwrap();
        assert_eq!(even_rev, vec![5, 3, 1]);
        assert!(resolve_pages(&PageSelection::Current, PageSubset::Even, false, 0, 6).is_err());
        assert_eq!(
            resolve_pages(
                &PageSelection::Custom("2-5,7".into()),
                PageSubset::Odd,
                false,
                0,
                10
            )
            .unwrap(),
            vec![2, 4, 6]
        );
    }

    #[test]
    fn ten_thousand_page_range_resolves_without_truncation() {
        let resolved =
            resolve_pages(&PageSelection::All, PageSubset::All, false, 0, 10_000).unwrap();
        assert_eq!(resolved.len(), 10_000);
        assert_eq!(resolved[0], 0);
        assert_eq!(resolved[9_999], 9_999);
        assert_eq!(format_page_summary(&resolved), "1-10000");
    }
}
