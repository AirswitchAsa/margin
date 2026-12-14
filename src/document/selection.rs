use super::Row;
use crate::review::{LineRange, Side};

pub const NO_SOURCE: &str = "No source line here to comment on";
pub const MIXED_SIDES: &str = "Selection mixes removed and added lines; select lines from one side";

/// Reduces a row selection to a line range on a single source side.
/// Synthetic rows inside the selection are ignored.
pub fn resolve(rows: &[Row], a: usize, b: usize) -> Result<(Side, LineRange), &'static str> {
    let (lo, hi) = (a.min(b), a.max(b).min(rows.len().saturating_sub(1)));
    let selected: Vec<&Row> = rows
        .get(lo..=hi)
        .unwrap_or_default()
        .iter()
        .filter(|row| row.is_source())
        .collect();
    if selected.is_empty() {
        return Err(NO_SOURCE);
    }
    for side in [Side::New, Side::Old] {
        let lines: Option<Vec<u32>> = selected.iter().map(|row| row.line_on(side)).collect();
        if let Some(lines) = lines {
            let start = lines.iter().copied().min().unwrap_or(1);
            let end = lines.iter().copied().max().unwrap_or(start);
            return Ok((side, LineRange::new(start, end)));
        }
    }
    Err(MIXED_SIDES)
}

/// Like `resolve`, for a side-by-side diff: only the rows that have a line
/// on `side` count, so a selection in one pane never mixes sides.
pub fn resolve_on(
    rows: &[Row],
    a: usize,
    b: usize,
    side: Side,
) -> Result<(Side, LineRange), &'static str> {
    let (lo, hi) = (a.min(b), a.max(b).min(rows.len().saturating_sub(1)));
    let lines: Vec<u32> = rows
        .get(lo..=hi)
        .unwrap_or_default()
        .iter()
        .filter_map(|row| row.line_on(side))
        .collect();
    match (lines.iter().min(), lines.iter().max()) {
        (Some(start), Some(end)) => Ok((side, LineRange::new(*start, *end))),
        _ => resolve(rows, a, b),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::RowKind;

    fn row(kind: RowKind, old: Option<u32>, new: Option<u32>) -> Row {
        Row {
            kind,
            old,
            new,
            text: String::new(),
            emphasis: Vec::new(),
        }
    }

    fn rows() -> Vec<Row> {
        vec![
            row(RowKind::HunkHeader, None, None),
            row(RowKind::Context, Some(40), Some(40)),
            row(RowKind::Deletion, Some(41), None),
            row(RowKind::Addition, None, Some(41)),
            row(RowKind::Addition, None, Some(42)),
            row(RowKind::Context, Some(42), Some(43)),
            row(RowKind::Fold { len: 9 }, Some(43), Some(44)),
        ]
    }

    #[test]
    fn single_rows_pick_their_own_side() {
        let rows = rows();
        assert_eq!(
            resolve(&rows, 1, 1),
            Ok((Side::New, LineRange::new(40, 40)))
        );
        assert_eq!(
            resolve(&rows, 2, 2),
            Ok((Side::Old, LineRange::new(41, 41)))
        );
        assert_eq!(
            resolve(&rows, 3, 3),
            Ok((Side::New, LineRange::new(41, 41)))
        );
    }

    #[test]
    fn ranges_stay_on_one_side() {
        let rows = rows();
        assert_eq!(
            resolve(&rows, 5, 3),
            Ok((Side::New, LineRange::new(41, 43)))
        );
        assert_eq!(
            resolve(&rows, 1, 2),
            Ok((Side::Old, LineRange::new(40, 41)))
        );
        assert_eq!(
            resolve(&rows, 0, 1),
            Ok((Side::New, LineRange::new(40, 40)))
        );
    }

    #[test]
    fn side_by_side_selections_keep_to_one_pane() {
        let rows = rows();
        assert_eq!(
            resolve_on(&rows, 1, 4, Side::New),
            Ok((Side::New, LineRange::new(40, 42)))
        );
        assert_eq!(
            resolve_on(&rows, 1, 4, Side::Old),
            Ok((Side::Old, LineRange::new(40, 41)))
        );
        assert_eq!(
            resolve_on(&rows, 3, 3, Side::Old),
            Ok((Side::New, LineRange::new(41, 41)))
        );
    }

    #[test]
    fn mixed_sides_and_synthetic_rows_are_rejected() {
        let rows = rows();
        assert_eq!(resolve(&rows, 2, 3), Err(MIXED_SIDES));
        assert_eq!(resolve(&rows, 0, 0), Err(NO_SOURCE));
        assert_eq!(resolve(&rows, 6, 6), Err(NO_SOURCE));
    }
}
