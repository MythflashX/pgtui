use unicode_width::UnicodeWidthStr;

#[derive(Debug, Clone, Default)]
pub struct ResultSet {
    pub columns: Vec<String>,
    /// Cell values; None represents SQL NULL.
    pub rows: Vec<Vec<Option<String>>>,
    /// Total rows reported by the server (may exceed rows.len() when truncated).
    pub total_rows: u64,
    pub truncated: bool,
}

/// What a visual selection spans.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelMode {
    Cell,
    Row,
}

/// Output shape for copied cells.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CopyFmt {
    Tsv,
    Csv,
}

impl CopyFmt {
    fn sep(self) -> char {
        match self {
            CopyFmt::Tsv => '\t',
            CopyFmt::Csv => ',',
        }
    }

    /// TSV has no escape mechanism, so embedded separators become spaces;
    /// CSV gets RFC-4180 quoting.
    fn field(self, s: &str) -> String {
        match self {
            CopyFmt::Tsv => s.replace(['\t', '\n', '\r'], " "),
            CopyFmt::Csv => {
                if s.contains([',', '"', '\n', '\r']) {
                    format!("\"{}\"", s.replace('"', "\"\""))
                } else {
                    s.to_string()
                }
            }
        }
    }
}

/// Scroll/selection state over a ResultSet.
#[derive(Debug, Clone)]
pub struct Grid {
    pub rs: ResultSet,
    pub sel_row: usize,
    pub sel_col: usize,
    pub row_off: usize,
    pub col_off: usize,
    pub widths: Vec<u16>,
    /// Viewport height in data rows, updated by the renderer.
    pub view_h: usize,
    /// Fixed corner of a visual selection; None means "just the cursor cell".
    pub anchor: Option<(usize, usize)>,
    pub sel_mode: SelMode,
}

impl Grid {
    pub fn new(rs: ResultSet) -> Self {
        let widths = compute_widths(&rs);
        Self {
            rs,
            sel_row: 0,
            sel_col: 0,
            row_off: 0,
            col_off: 0,
            widths,
            view_h: 10,
            anchor: None,
            sel_mode: SelMode::Cell,
        }
    }

    pub fn cell(&self, row: usize, col: usize) -> Option<&Option<String>> {
        self.rs.rows.get(row).and_then(|r| r.get(col))
    }

    pub fn selected_cell_text(&self) -> Option<String> {
        self.cell(self.sel_row, self.sel_col)
            .map(|c| c.clone().unwrap_or_else(|| "NULL".into()))
    }

    pub fn selected_row_tsv(&self) -> Option<String> {
        self.rs.rows.get(self.sel_row).map(|r| {
            r.iter()
                .map(|c| c.clone().unwrap_or_default())
                .collect::<Vec<_>>()
                .join("\t")
        })
    }

    pub fn start_visual(&mut self, mode: SelMode) {
        self.anchor = Some((self.sel_row, self.sel_col));
        self.sel_mode = mode;
    }

    pub fn clear_visual(&mut self) {
        self.anchor = None;
        self.sel_mode = SelMode::Cell;
    }

    pub fn visual(&self) -> bool {
        self.anchor.is_some()
    }

    /// Inclusive ((row0, col0), (row1, col1)). With no anchor this is just the
    /// cursor cell, so every caller can treat "no selection" as a 1x1 block.
    pub fn selection_bounds(&self) -> ((usize, usize), (usize, usize)) {
        let (ar, ac) = self.anchor.unwrap_or((self.sel_row, self.sel_col));
        let (r0, r1) = (ar.min(self.sel_row), ar.max(self.sel_row));
        let (c0, c1) = if self.anchor.is_some() && self.sel_mode == SelMode::Row {
            (0, self.rs.columns.len().saturating_sub(1))
        } else {
            (ac.min(self.sel_col), ac.max(self.sel_col))
        };
        ((r0, c0), (r1, c1))
    }

    pub fn in_selection(&self, row: usize, col: usize) -> bool {
        let ((r0, c0), (r1, c1)) = self.selection_bounds();
        row >= r0 && row <= r1 && col >= c0 && col <= c1
    }

    /// Selected cells as text. A single cell copies bare (no header), which is
    /// what you want when grabbing one id; anything larger gets a header row.
    pub fn selection_text(&self, fmt: CopyFmt) -> String {
        let ((r0, c0), (r1, c1)) = self.selection_bounds();
        if self.rs.columns.is_empty() || self.rs.rows.is_empty() {
            return String::new();
        }
        if r0 == r1 && c0 == c1 {
            return self
                .cell(r0, c0)
                .map(|c| c.clone().unwrap_or_else(|| "NULL".into()))
                .unwrap_or_default();
        }
        let sep = fmt.sep().to_string();
        let mut out = String::new();
        out.push_str(
            &(c0..=c1)
                .filter_map(|c| self.rs.columns.get(c))
                .map(|c| fmt.field(c))
                .collect::<Vec<_>>()
                .join(&sep),
        );
        out.push('\n');
        for r in r0..=r1 {
            out.push_str(
                &(c0..=c1)
                    .map(|c| {
                        self.cell(r, c)
                            .and_then(|v| v.as_deref())
                            .map(|s| fmt.field(s))
                            .unwrap_or_default()
                    })
                    .collect::<Vec<_>>()
                    .join(&sep),
            );
            out.push('\n');
        }
        out
    }

    /// Number of cells the selection covers, for status feedback.
    pub fn selection_size(&self) -> (usize, usize) {
        let ((r0, c0), (r1, c1)) = self.selection_bounds();
        (r1 - r0 + 1, c1 - c0 + 1)
    }

    pub fn move_sel(&mut self, dr: i32, dc: i32) {
        let nrows = self.rs.rows.len();
        let ncols = self.rs.columns.len();
        if nrows == 0 || ncols == 0 {
            return;
        }
        self.sel_row = add_clamped(self.sel_row, dr, nrows - 1);
        self.sel_col = add_clamped(self.sel_col, dc, ncols - 1);
        self.ensure_visible();
    }

    pub fn goto_top(&mut self) {
        self.sel_row = 0;
        self.ensure_visible();
    }

    pub fn goto_bottom(&mut self) {
        self.sel_row = self.rs.rows.len().saturating_sub(1);
        self.ensure_visible();
    }

    pub fn first_col(&mut self) {
        self.sel_col = 0;
        self.ensure_visible();
    }

    pub fn last_col(&mut self) {
        self.sel_col = self.rs.columns.len().saturating_sub(1);
        self.ensure_visible();
    }

    pub fn half_page(&mut self, down: bool) {
        let half = (self.view_h / 2).max(1) as i32;
        self.move_sel(if down { half } else { -half }, 0);
    }

    pub fn ensure_visible(&mut self) {
        let h = self.view_h.max(1);
        if self.sel_row < self.row_off {
            self.row_off = self.sel_row;
        }
        if self.sel_row >= self.row_off + h {
            self.row_off = self.sel_row + 1 - h;
        }
        if self.sel_col < self.col_off {
            self.col_off = self.sel_col;
        }
        // Horizontal visibility is resolved by the renderer, which knows the
        // pane width; it may advance col_off further so the selection fits.
    }

    pub fn to_csv(&self) -> String {
        let mut out = String::new();
        let esc = |s: &str| -> String {
            if s.contains(',') || s.contains('"') || s.contains('\n') {
                format!("\"{}\"", s.replace('"', "\"\""))
            } else {
                s.to_string()
            }
        };
        out.push_str(
            &self
                .rs
                .columns
                .iter()
                .map(|c| esc(c))
                .collect::<Vec<_>>()
                .join(","),
        );
        out.push('\n');
        for row in &self.rs.rows {
            out.push_str(
                &row.iter()
                    .map(|c| c.as_deref().map(esc).unwrap_or_default())
                    .collect::<Vec<_>>()
                    .join(","),
            );
            out.push('\n');
        }
        out
    }
}

fn add_clamped(v: usize, d: i32, max: usize) -> usize {
    if d < 0 {
        v.saturating_sub((-d) as usize)
    } else {
        (v + d as usize).min(max)
    }
}

fn compute_widths(rs: &ResultSet) -> Vec<u16> {
    let mut widths: Vec<u16> = rs
        .columns
        .iter()
        .map(|c| c.width().clamp(3, 40) as u16)
        .collect();
    for row in rs.rows.iter().take(200) {
        for (i, cell) in row.iter().enumerate() {
            if i >= widths.len() {
                break;
            }
            let w = cell
                .as_deref()
                .map(|s| s.width())
                .unwrap_or(4) // "NULL"
                .clamp(3, 40) as u16;
            widths[i] = widths[i].max(w);
        }
    }
    widths
}
