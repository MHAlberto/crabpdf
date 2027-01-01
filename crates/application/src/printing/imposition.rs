//! Mathematical sheet imposition: standard 1-up, N-up (2/4/6/9/16),
//! saddle-stitch booklets (with automatic blank padding), alternating binding gutters,
//! and manual duplex face ordering.
use crabpdf_core::document::{Bounds, PageSize};
use serde::{Deserialize, Serialize};

use super::capabilities::RectMm;
use super::geometry::{
    MarginsPt, PagePlacementTransform, RectPt, compute_slot_transform, mm_to_pt,
};
use super::settings::{
    BindingGutterMm, BookletBinding, BookletSubset, DuplexMode, GutterEdge, ImpositionMode,
    MarginsMm, NupLayout, NupOrder, ScaleMode,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SheetFaceSide {
    Front,
    Back,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct SlotAssignment {
    /// Zero-based logical document page index, or `None` for an explicit blank filler slot.
    pub source_page: Option<usize>,
    pub slot_index: usize,
    pub slot_rect_pt: RectPt,
    pub transform: Option<PagePlacementTransform>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SheetFace {
    pub sheet_index: usize,
    pub side: SheetFaceSide,
    pub paper_pt: (f64, f64),
    pub printable_rect_pt: RectPt,
    pub content_area_pt: RectPt,
    pub effective_margins_pt: MarginsPt,
    pub slots: Vec<SlotAssignment>,
    pub draw_slot_borders: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PhysicalSheet {
    pub sheet_index: usize,
    pub front: SheetFace,
    pub back: Option<SheetFace>,
}

pub struct ImpositionInput<'a> {
    pub selected_pages: &'a [usize],
    pub page_sizes_pt: &'a [PageSize],
    pub paper_mm: (f64, f64),
    pub printable_mm: RectMm,
    pub margins_mm: MarginsMm,
    pub gutter: BindingGutterMm,
    pub scale: ScaleMode,
    pub auto_rotate: bool,
    pub center: bool,
    pub duplex: DuplexMode,
    pub imposition: ImpositionMode,
    pub region_crop: Option<(usize, Bounds)>,
}

fn face_content_area(
    paper_pt: (f64, f64),
    printable_pt: RectPt,
    base_margins: MarginsPt,
    gutter: BindingGutterMm,
    side: SheetFaceSide,
    two_sided: bool,
) -> Result<(RectPt, MarginsPt), &'static str> {
    let mut m = base_margins;
    let gutter_pt = mm_to_pt(gutter.clamped().width_mm);
    if gutter_pt > 0.0 {
        let mirror = two_sided && gutter.mirror_on_duplex && side == SheetFaceSide::Back;
        match gutter.edge {
            GutterEdge::Left => {
                if mirror {
                    m.right += gutter_pt;
                } else {
                    m.left += gutter_pt;
                }
            }
            GutterEdge::Top => {
                m.top += gutter_pt;
            }
        }
    }
    let user_rect = RectPt::new(
        m.left,
        m.top,
        (paper_pt.0 - m.left - m.right).max(0.0),
        (paper_pt.1 - m.top - m.bottom).max(0.0),
    );
    // Content area is the intersection of user margins/gutter and hardware printable area.
    let area = user_rect.intersect(printable_pt);
    if area.width < 12.0 || area.height < 12.0 {
        return Err(
            "Los márgenes y el margen de encuadernación dejan un área imprimible demasiado pequeña.",
        );
    }
    Ok((area, m))
}

fn slot_rects_for_grid(
    content_area: RectPt,
    cols: usize,
    rows: usize,
    order: NupOrder,
    gap_pt: f64,
) -> Vec<RectPt> {
    let total_gap_x = gap_pt * (cols.saturating_sub(1)) as f64;
    let total_gap_y = gap_pt * (rows.saturating_sub(1)) as f64;
    let cell_w = ((content_area.width - total_gap_x) / cols as f64).max(1.0);
    let cell_h = ((content_area.height - total_gap_y) / rows as f64).max(1.0);

    let mut coords = Vec::with_capacity(cols * rows);
    match order {
        NupOrder::LeftToRightTopToBottom => {
            for r in 0..rows {
                for c in 0..cols {
                    coords.push((c, r));
                }
            }
        }
        NupOrder::RightToLeftTopToBottom => {
            for r in 0..rows {
                for c in (0..cols).rev() {
                    coords.push((c, r));
                }
            }
        }
        NupOrder::TopToBottomLeftToRight => {
            for c in 0..cols {
                for r in 0..rows {
                    coords.push((c, r));
                }
            }
        }
        NupOrder::TopToBottomRightToLeft => {
            for c in (0..cols).rev() {
                for r in 0..rows {
                    coords.push((c, r));
                }
            }
        }
    }

    coords
        .into_iter()
        .map(|(c, r)| {
            RectPt::new(
                content_area.x + c as f64 * (cell_w + gap_pt),
                content_area.y + r as f64 * (cell_h + gap_pt),
                cell_w,
                cell_h,
            )
        })
        .collect()
}

fn page_dimensions_pt(page_sizes: &[PageSize], index: usize) -> (f64, f64) {
    page_sizes
        .get(index)
        .filter(|s| s.width.is_finite() && s.height.is_finite() && s.width > 0.0 && s.height > 0.0)
        .map(|s| (f64::from(s.width), f64::from(s.height)))
        .unwrap_or((595.2756, 841.8898))
}

struct FaceGrid {
    cols: usize,
    rows: usize,
    order: NupOrder,
    draw_slot_borders: bool,
    two_sided: bool,
}

fn build_face(
    sheet_index: usize,
    side: SheetFaceSide,
    pages_in_slots: &[Option<usize>],
    grid: FaceGrid,
    input: &ImpositionInput<'_>,
) -> Result<SheetFace, &'static str> {
    let paper_pt = (mm_to_pt(input.paper_mm.0), mm_to_pt(input.paper_mm.1));
    let printable_rect_pt = RectPt::from_mm(input.printable_mm);
    let base_margins = MarginsPt::from_mm(input.margins_mm);
    let (content_area_pt, effective_margins_pt) = face_content_area(
        paper_pt,
        printable_rect_pt,
        base_margins,
        input.gutter,
        side,
        grid.two_sided,
    )?;

    let gap_pt = if grid.cols * grid.rows > 1 {
        mm_to_pt(3.0)
    } else {
        0.0
    };
    let slot_rects = slot_rects_for_grid(content_area_pt, grid.cols, grid.rows, grid.order, gap_pt);
    let mut slots = Vec::with_capacity(slot_rects.len());

    // For N-up / booklet imposition, always fit/shrink into the cell unless user chose Actual/Custom.
    let slot_scale = match input.imposition {
        ImpositionMode::Standard => input.scale,
        ImpositionMode::Nup { .. } | ImpositionMode::Booklet { .. } => match input.scale {
            ScaleMode::Actual => ScaleMode::Fit,
            other => other,
        },
    };
    // Booklet pages preserve natural upright orientation on a landscape sheet.
    let slot_auto_rotate = match input.imposition {
        ImpositionMode::Booklet { .. } => false,
        _ => input.auto_rotate,
    };

    for (slot_index, slot_rect_pt) in slot_rects.into_iter().enumerate() {
        let source_page = pages_in_slots.get(slot_index).copied().flatten();
        let transform = if let Some(page_idx) = source_page {
            let crop = input
                .region_crop
                .filter(|(p, _)| *p == page_idx)
                .map(|(_, b)| b);
            Some(compute_slot_transform(
                page_dimensions_pt(input.page_sizes_pt, page_idx),
                slot_rect_pt,
                slot_scale,
                slot_auto_rotate,
                input.center,
                crop,
            )?)
        } else {
            None
        };
        slots.push(SlotAssignment {
            source_page,
            slot_index,
            slot_rect_pt,
            transform,
        });
    }

    Ok(SheetFace {
        sheet_index,
        side,
        paper_pt,
        printable_rect_pt,
        content_area_pt,
        effective_margins_pt,
        slots,
        draw_slot_borders: grid.draw_slot_borders,
    })
}

pub type BookletSheetSlots = ([Option<usize>; 2], [Option<usize>; 2]);

/// Computes exact saddle-stitch booklet pairs `(front, back)`
/// for `selected_pages`, padding non-multiples of 4 with explicit `None` blank pages.
pub fn booklet_sheet_slots(
    selected_pages: &[usize],
    binding: BookletBinding,
) -> Vec<BookletSheetSlots> {
    let n = selected_pages.len();
    if n == 0 {
        return Vec::new();
    }
    let padded = n.div_ceil(4) * 4;
    let sheet_count = padded / 4;
    let get = |logical: usize| selected_pages.get(logical).copied();
    let mut sheets = Vec::with_capacity(sheet_count);
    for k in 0..sheet_count {
        let outer_last = get(padded - 1 - 2 * k);
        let outer_first = get(2 * k);
        let inner_first = get(2 * k + 1);
        let inner_last = get(padded - 2 - 2 * k);
        let (front, back) = match binding {
            BookletBinding::Left => ([outer_last, outer_first], [inner_first, inner_last]),
            BookletBinding::Right => ([outer_first, outer_last], [inner_last, inner_first]),
        };
        sheets.push((front, back));
    }
    sheets
}

/// Builds the complete sequence of physical sheets and faces for a `PrintPlan`.
pub fn impose_sheets(input: &ImpositionInput<'_>) -> Result<Vec<PhysicalSheet>, &'static str> {
    if input.selected_pages.is_empty() {
        return Err("No hay páginas seleccionadas para componer.");
    }
    let landscape_sheet = input.paper_mm.0 > input.paper_mm.1;

    match input.imposition {
        ImpositionMode::Booklet { binding, subset } => {
            let pairs = booklet_sheet_slots(input.selected_pages, binding);
            let mut sheets = Vec::with_capacity(pairs.len());
            for (sheet_index, (front_pages, back_pages)) in pairs.into_iter().enumerate() {
                let booklet_grid = FaceGrid {
                    cols: 2,
                    rows: 1,
                    order: NupOrder::LeftToRightTopToBottom,
                    draw_slot_borders: false,
                    two_sided: true,
                };
                let make_front = || {
                    build_face(
                        sheet_index,
                        SheetFaceSide::Front,
                        &front_pages,
                        FaceGrid { ..booklet_grid },
                        input,
                    )
                };
                let make_back = || {
                    build_face(
                        sheet_index,
                        SheetFaceSide::Back,
                        &back_pages,
                        FaceGrid { ..booklet_grid },
                        input,
                    )
                };
                match subset {
                    BookletSubset::BothSides => sheets.push(PhysicalSheet {
                        sheet_index,
                        front: make_front()?,
                        back: Some(make_back()?),
                    }),
                    BookletSubset::FrontOnly => sheets.push(PhysicalSheet {
                        sheet_index,
                        front: make_front()?,
                        back: None,
                    }),
                    BookletSubset::BackOnly => sheets.push(PhysicalSheet {
                        sheet_index,
                        front: make_back()?,
                        back: None,
                    }),
                }
            }
            if subset == BookletSubset::BackOnly {
                sheets.reverse();
            }
            Ok(sheets)
        }
        ImpositionMode::Standard | ImpositionMode::Nup { .. } => {
            let (layout, order, draw_borders) = match input.imposition {
                ImpositionMode::Nup {
                    layout,
                    order,
                    draw_borders,
                } => (layout, order, draw_borders),
                _ => (NupLayout::One, NupOrder::LeftToRightTopToBottom, false),
            };
            let per_face = layout.count();
            let (cols, rows) = layout.grid(landscape_sheet);
            let two_sided = input.duplex.is_two_sided();

            // Partition selected pages into faces of `per_face` slots each.
            let raw_faces: Vec<Vec<Option<usize>>> = input
                .selected_pages
                .chunks(per_face)
                .map(|chunk| {
                    let mut v: Vec<Option<usize>> = chunk.iter().copied().map(Some).collect();
                    v.resize(per_face, None);
                    v
                })
                .collect();

            match input.duplex {
                DuplexMode::Simplex => {
                    let mut sheets = Vec::with_capacity(raw_faces.len());
                    for (sheet_index, face_pages) in raw_faces.iter().enumerate() {
                        let front = build_face(
                            sheet_index,
                            SheetFaceSide::Front,
                            face_pages,
                            FaceGrid {
                                cols,
                                rows,
                                order,
                                draw_slot_borders: draw_borders,
                                two_sided: false,
                            },
                            input,
                        )?;
                        sheets.push(PhysicalSheet {
                            sheet_index,
                            front,
                            back: None,
                        });
                    }
                    Ok(sheets)
                }
                DuplexMode::LongEdge | DuplexMode::ShortEdge => {
                    let mut sheets = Vec::with_capacity(raw_faces.len().div_ceil(2));
                    for (sheet_index, pair) in raw_faces.chunks(2).enumerate() {
                        let front = build_face(
                            sheet_index,
                            SheetFaceSide::Front,
                            &pair[0],
                            FaceGrid {
                                cols,
                                rows,
                                order,
                                draw_slot_borders: draw_borders,
                                two_sided,
                            },
                            input,
                        )?;
                        let back = if pair.len() == 2 {
                            Some(build_face(
                                sheet_index,
                                SheetFaceSide::Back,
                                &pair[1],
                                FaceGrid {
                                    cols,
                                    rows,
                                    order,
                                    draw_slot_borders: draw_borders,
                                    two_sided,
                                },
                                input,
                            )?)
                        } else {
                            // Odd trailing face on duplex still consumes a blank back face.
                            None
                        };
                        sheets.push(PhysicalSheet {
                            sheet_index,
                            front,
                            back,
                        });
                    }
                    Ok(sheets)
                }
                DuplexMode::ManualOddFirst => {
                    // Emit only front faces (0, 2, 4...) for Pass 1 of manual duplex.
                    let mut sheets = Vec::new();
                    for (sheet_index, pair) in raw_faces.chunks(2).enumerate() {
                        let front = build_face(
                            sheet_index,
                            SheetFaceSide::Front,
                            &pair[0],
                            FaceGrid {
                                cols,
                                rows,
                                order,
                                draw_slot_borders: draw_borders,
                                two_sided: true,
                            },
                            input,
                        )?;
                        sheets.push(PhysicalSheet {
                            sheet_index,
                            front,
                            back: None,
                        });
                    }
                    Ok(sheets)
                }
                DuplexMode::ManualEvenFirst => {
                    // Emit back faces in reverse sheet order for Pass 2 of manual duplex.
                    let mut sheets = Vec::new();
                    for (sheet_index, pair) in raw_faces.chunks(2).enumerate().rev() {
                        let blank = vec![None; per_face];
                        let back_pages = pair.get(1).unwrap_or(&blank);
                        let face = build_face(
                            sheet_index,
                            SheetFaceSide::Back,
                            back_pages,
                            FaceGrid {
                                cols,
                                rows,
                                order,
                                draw_slot_borders: draw_borders,
                                two_sided: true,
                            },
                            input,
                        )?;
                        sheets.push(PhysicalSheet {
                            sheet_index,
                            front: face,
                            back: None,
                        });
                    }
                    Ok(sheets)
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn booklet_imposition_is_bijective_and_pads_non_multiples_of_four() {
        for total in 1..=25 {
            let pages: Vec<usize> = (0..total).collect();
            let sheets = booklet_sheet_slots(&pages, BookletBinding::Left);
            let expected_sheets = total.div_ceil(4);
            assert_eq!(sheets.len(), expected_sheets, "total={total}");

            let mut seen = BTreeSet::new();
            let mut blanks = 0;
            for (front, back) in &sheets {
                for slot in front.iter().chain(back.iter()) {
                    match slot {
                        Some(p) => assert!(seen.insert(*p), "duplicate page {p} for total={total}"),
                        None => blanks += 1,
                    }
                }
            }
            assert_eq!(seen.len(), total, "missing pages for total={total}");
            assert_eq!(blanks, expected_sheets * 4 - total);
        }

        // Exact check for 5 pages (padded to 8, 2 sheets):
        // Sheet 0: Front = [None(8), Some(0)], Back = [Some(1), None(7)]
        // Sheet 1: Front = [None(6), Some(2)], Back = [Some(3), Some(4)]
        let s5 = booklet_sheet_slots(&[0, 1, 2, 3, 4], BookletBinding::Left);
        assert_eq!(s5[0], ([None, Some(0)], [Some(1), None]));
        assert_eq!(s5[1], ([None, Some(2)], [Some(3), Some(4)]));

        // Exact check for 8 pages (2 sheets):
        // Sheet 0: Front = [7, 0], Back = [1, 6]
        // Sheet 1: Front = [5, 2], Back = [3, 4]
        let s8 = booklet_sheet_slots(&[0, 1, 2, 3, 4, 5, 6, 7], BookletBinding::Left);
        assert_eq!(s8[0], ([Some(7), Some(0)], [Some(1), Some(6)]));
        assert_eq!(s8[1], ([Some(5), Some(2)], [Some(3), Some(4)]));
    }

    #[test]
    fn nup_all_layouts_cover_every_page_once() {
        let sizes = vec![
            PageSize {
                width: 595.0,
                height: 842.0
            };
            19
        ];
        let selected: Vec<usize> = (0..19).collect();
        for &layout in NupLayout::ALL {
            let input = ImpositionInput {
                selected_pages: &selected,
                page_sizes_pt: &sizes,
                paper_mm: (210.0, 297.0),
                printable_mm: RectMm::inset(210.0, 297.0, 5.0),
                margins_mm: MarginsMm::default(),
                gutter: BindingGutterMm::default(),
                scale: ScaleMode::Fit,
                auto_rotate: true,
                center: true,
                duplex: DuplexMode::Simplex,
                imposition: ImpositionMode::Nup {
                    layout,
                    order: NupOrder::LeftToRightTopToBottom,
                    draw_borders: true,
                },
                region_crop: None,
            };
            let sheets = impose_sheets(&input).unwrap();
            assert_eq!(sheets.len(), 19_usize.div_ceil(layout.count()));
            let visited: Vec<usize> = sheets
                .iter()
                .flat_map(|s| s.front.slots.iter())
                .filter_map(|slot| slot.source_page)
                .collect();
            assert_eq!(visited, selected);
        }
    }

    #[test]
    fn alternating_binding_gutter_mirrors_on_duplex_back_faces() {
        let sizes = vec![
            PageSize {
                width: 595.0,
                height: 842.0
            };
            2
        ];
        let input = ImpositionInput {
            selected_pages: &[0, 1],
            page_sizes_pt: &sizes,
            paper_mm: (210.0, 297.0),
            printable_mm: RectMm::full_sheet(210.0, 297.0),
            margins_mm: MarginsMm::uniform(10.0),
            gutter: BindingGutterMm {
                width_mm: 15.0,
                edge: GutterEdge::Left,
                mirror_on_duplex: true,
            },
            scale: ScaleMode::Fit,
            auto_rotate: false,
            center: true,
            duplex: DuplexMode::LongEdge,
            imposition: ImpositionMode::Standard,
            region_crop: None,
        };
        let sheets = impose_sheets(&input).unwrap();
        assert_eq!(sheets.len(), 1);
        let front = &sheets[0].front;
        let back = sheets[0].back.as_ref().unwrap();
        assert!((front.effective_margins_pt.left - mm_to_pt(25.0)).abs() < 1e-6);
        assert!((front.effective_margins_pt.right - mm_to_pt(10.0)).abs() < 1e-6);
        assert!((back.effective_margins_pt.left - mm_to_pt(10.0)).abs() < 1e-6);
        assert!((back.effective_margins_pt.right - mm_to_pt(25.0)).abs() < 1e-6);
    }
}
