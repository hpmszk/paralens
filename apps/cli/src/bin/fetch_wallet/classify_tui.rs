//! Live terminal UI for incremental wallet transaction classification.

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use alloy_primitives::B256;
use anyhow::Context;
use crossterm::event::{self, Event, KeyCode, KeyEventKind, MouseButton, MouseEventKind};
use paralens::reconstruction::ingestion::ChainId;
use paralens::registry::RegistryResolverImpl;
use paralens_wallet::presentation::intel_row::{WalletClassifyRowV4, WalletRowContext};
use ratatui::layout::{Constraint, Direction, Layout, Margin, Rect};
use ratatui::style::{Color, Modifier, Style, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::{
    Block, Borders, Cell, Gauge, Paragraph, Row, Scrollbar, ScrollbarOrientation, ScrollbarState,
    Table, TableState,
};
use ratatui::Frame;
use serde::{Deserialize, Serialize};

use crate::{
    classify_transaction, display_motifs, print_classify_table, print_summary_table, progress,
    progress_phase, progress_step, verbose_stage,
};
use paralens::reconstruction::ingestion::ChainProvider;
use paralens::wallet_query::WalletTxRef;

const CACHE_DIR: &str = ".cache";
/// Cap redraws during classification (~30 fps).
const DRAW_INTERVAL: Duration = Duration::from_millis(33);

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClassifyRow {
    #[serde(default)]
    pub schema_version: u32,
    pub hash: String,
    pub intent: String,
    #[serde(default)]
    pub intent_status: String,
    #[serde(default)]
    pub intent_confidence: String,
    #[serde(default)]
    pub signer: String,
    #[serde(default)]
    pub actor: String,
    #[serde(default)]
    pub block_number: u64,
    #[serde(default)]
    pub reverted: bool,
    #[serde(default, alias = "gas_usd")]
    pub fee_usd: String,
    #[serde(default)]
    pub received_usd: String,
    #[serde(default, alias = "pnl_usd")]
    pub net_tx_usd: String,
    #[serde(default)]
    pub priced: String,
    #[serde(default)]
    pub flags: String,
    pub motifs: String,
    #[serde(default)]
    pub fragments: String,
    #[serde(default)]
    pub gas_native: String,
    #[serde(default)]
    pub unpriced_assets: String,
    #[serde(default)]
    pub warnings: String,
    #[serde(default)]
    pub refusals: String,
    #[serde(default)]
    pub legacy_pnl_usd: String,
}

/// Migrate checkpoint rows from the old `gas` / `partial $pnl` display format.
fn sanitize_classify_row(row: &mut ClassifyRow) {
    if row.schema_version == 0 {
        row.schema_version = 1;
    }
    if row.net_tx_usd.is_empty() {
        row.net_tx_usd = "—".into();
    }
    if row.intent_status.is_empty() {
        row.intent_status = "Unknown".into();
    }
    if row.intent_confidence.is_empty() {
        row.intent_confidence = "Low".into();
    }
    if row.signer.is_empty() {
        row.signer = "—".into();
    }
    if row.actor.is_empty() {
        row.actor = "—".into();
    }
    if row.priced.is_empty() {
        row.priced = "0/0".into();
    }
    if row.flags.is_empty() {
        row.flags = if row.intent.starts_with("error:") {
            "err".into()
        } else {
            "legacy".into()
        };
    }
    if let Some(rest) = row.net_tx_usd.strip_prefix("partial ") {
        let value = rest.trim();
        if row.received_usd.is_empty() || row.received_usd == "—" {
            row.received_usd = if value.starts_with('$') {
                value.to_string()
            } else {
                format!("${value}")
            };
        }
        row.net_tx_usd = "—".into();
    }
}

impl From<WalletClassifyRowV4> for ClassifyRow {
    fn from(row: WalletClassifyRowV4) -> Self {
        Self {
            schema_version: row.schema_version,
            hash: row.hash,
            intent: row.intent,
            intent_status: row.intent_status,
            intent_confidence: row.intent_confidence,
            signer: row.signer,
            actor: row.actor,
            block_number: row.block_number,
            reverted: row.reverted,
            fee_usd: row.fee_usd.text,
            received_usd: row.received_usd.text,
            net_tx_usd: row.net_tx_usd.text,
            priced: row.priced,
            flags: row.flags.join(","),
            motifs: row.motifs,
            fragments: row.fragments,
            gas_native: row.gas_native,
            unpriced_assets: row
                .unpriced_assets
                .into_iter()
                .map(|asset| asset.label)
                .collect::<Vec<_>>()
                .join(", "),
            warnings: row.warnings.join(", "),
            refusals: row.refusals.join("; "),
            legacy_pnl_usd: row.legacy_pnl_usd.unwrap_or_default(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClassifyCheckpoint {
    pub address: String,
    pub total: usize,
    pub next_index: usize,
    pub rows: Vec<ClassifyRow>,
    pub summary: BTreeMap<String, usize>,
    pub unclassified_count: usize,
}

pub struct ClassifyRunResult {
    pub rows: Vec<ClassifyRow>,
    pub summary: BTreeMap<String, usize>,
    pub unclassified_count: usize,
    pub elapsed_ms: u128,
    pub stopped_early: bool,
}

pub fn classify_checkpoint_path(address: &str) -> PathBuf {
    Path::new(CACHE_DIR)
        .join("wallets")
        .join(format!("{address}.classify_checkpoint.json"))
}

pub fn load_classify_checkpoint(path: &Path) -> anyhow::Result<Option<ClassifyCheckpoint>> {
    if !path.exists() {
        return Ok(None);
    }
    let bytes = fs::read(path).with_context(|| format!("read {}", path.display()))?;
    let mut checkpoint: ClassifyCheckpoint = serde_json::from_slice(&bytes)?;
    for row in &mut checkpoint.rows {
        sanitize_classify_row(row);
    }
    Ok(Some(checkpoint))
}

pub fn save_classify_checkpoint(
    path: &Path,
    checkpoint: &ClassifyCheckpoint,
) -> anyhow::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, serde_json::to_vec_pretty(checkpoint)?)?;
    Ok(())
}

pub fn delete_classify_checkpoint(path: &Path) -> anyhow::Result<()> {
    if path.exists() {
        fs::remove_file(path)?;
    }
    Ok(())
}

/// Pre-rendered table row (newest-first display order).
struct DisplayRow {
    seq: usize,
    hash_short: String,
    intent: String,
    actor_short: String,
    fee_usd: String,
    net_tx_usd: String,
    priced: String,
    flags: String,
}

struct App {
    wallet: String,
    total: usize,
    next_index: usize,
    rows: Vec<ClassifyRow>,
    display_rows: Vec<DisplayRow>,
    summary: BTreeMap<String, usize>,
    unclassified_count: usize,
    current_hash: Option<String>,
    finished: bool,
    paused: bool,
    stopped: bool,
    should_quit: bool,
    auto_follow: bool,
    started: Instant,
    pause_accumulated: Duration,
    pause_started: Option<Instant>,
    table_state: TableState,
    scroll_state: ScrollbarState,
    table_area: Rect,
    selected_panel_area: Rect,
    table_body_rows: u16,
    copy_notice: Option<(Instant, String)>,
    dirty: bool,
    last_draw: Instant,
}

impl App {
    fn new(wallet: &str, total: usize, checkpoint: Option<ClassifyCheckpoint>) -> Self {
        let mut app = Self {
            wallet: wallet.to_string(),
            total,
            next_index: 0,
            rows: Vec::with_capacity(total),
            display_rows: Vec::with_capacity(total),
            summary: BTreeMap::new(),
            unclassified_count: 0,
            current_hash: None,
            finished: false,
            paused: false,
            stopped: false,
            should_quit: false,
            auto_follow: true,
            started: Instant::now(),
            pause_accumulated: Duration::ZERO,
            pause_started: None,
            table_state: TableState::default(),
            scroll_state: ScrollbarState::default(),
            table_area: Rect::default(),
            selected_panel_area: Rect::default(),
            table_body_rows: 1,
            copy_notice: None,
            dirty: true,
            last_draw: Instant::now(),
        };
        if let Some(cp) = checkpoint {
            app.next_index = cp.next_index.min(total);
            app.rows = cp.rows;
            app.summary = cp.summary;
            app.unclassified_count = cp.unclassified_count;
            app.rebuild_display_cache();
            app.follow_latest();
        }
        app
    }

    fn mark_dirty(&mut self) {
        self.dirty = true;
    }

    fn rebuild_display_cache(&mut self) {
        self.display_rows = self
            .rows
            .iter()
            .enumerate()
            .rev()
            .map(|(orig_idx, row)| DisplayRow {
                seq: orig_idx + 1,
                hash_short: short_hash(&row.hash),
                intent: row.intent.clone(),
                actor_short: short_hash(&row.actor),
                fee_usd: row.fee_usd.clone(),
                net_tx_usd: row.net_tx_usd.clone(),
                priced: row.priced.clone(),
                flags: row.flags.clone(),
            })
            .collect();
    }

    fn push_display_row(&mut self, row: &ClassifyRow) {
        let seq = self.rows.len();
        self.display_rows.insert(
            0,
            DisplayRow {
                seq,
                hash_short: short_hash(&row.hash),
                intent: row.intent.clone(),
                actor_short: short_hash(&row.actor),
                fee_usd: row.fee_usd.clone(),
                net_tx_usd: row.net_tx_usd.clone(),
                priced: row.priced.clone(),
                flags: row.flags.clone(),
            },
        );
    }

    fn set_current(&mut self, hash: &str) {
        self.current_hash = Some(hash.to_string());
        self.mark_dirty();
    }

    fn clear_current(&mut self) {
        self.current_hash = None;
        self.mark_dirty();
    }

    fn push_row(&mut self, row: ClassifyRow, unclassified: bool) {
        if unclassified {
            self.unclassified_count += 1;
        }
        *self.summary.entry(row.intent.clone()).or_default() += 1;
        self.push_display_row(&row);
        self.rows.push(row);
        self.next_index += 1;
        if self.auto_follow {
            self.follow_latest();
        } else {
            self.ensure_selection_visible();
        }
        self.mark_dirty();
    }

    fn follow_latest(&mut self) {
        if self.display_rows.is_empty() {
            return;
        }
        *self.table_state.selected_mut() = Some(0);
        *self.table_state.offset_mut() = 0;
        self.sync_scrollbar();
    }

    fn set_selection(&mut self, display_idx: usize) {
        if self.display_rows.is_empty() {
            return;
        }
        let idx = display_idx.min(self.display_rows.len() - 1);
        self.auto_follow = false;
        *self.table_state.selected_mut() = Some(idx);
        self.ensure_selection_visible();
        self.mark_dirty();
    }

    fn move_selection(&mut self, delta: i32) {
        if self.display_rows.is_empty() {
            return;
        }
        let cur = self.table_state.selected().unwrap_or(0) as i32;
        let max = self.display_rows.len().saturating_sub(1) as i32;
        let next = (cur + delta).clamp(0, max) as usize;
        self.set_selection(next);
    }

    fn ensure_selection_visible(&mut self) {
        let Some(selected) = self.table_state.selected() else {
            return;
        };
        let viewport = self.table_body_rows.max(1) as usize;
        let offset = self.table_state.offset();
        if selected < offset {
            *self.table_state.offset_mut() = selected;
        } else if selected >= offset.saturating_add(viewport) {
            *self.table_state.offset_mut() = selected.saturating_sub(viewport.saturating_sub(1));
        }
        self.sync_scrollbar();
    }

    fn sync_scrollbar(&mut self) {
        let len = self.display_rows.len();
        self.scroll_state = ScrollbarState::new(len);
        if len > 0 {
            self.scroll_state = self.scroll_state.position(self.table_state.offset());
        }
    }

    fn toggle_pause(&mut self) {
        if self.paused {
            self.paused = false;
            if let Some(started) = self.pause_started.take() {
                self.pause_accumulated += started.elapsed();
            }
        } else {
            self.paused = true;
            self.pause_started = Some(Instant::now());
        }
        self.mark_dirty();
    }

    fn elapsed_ms(&self) -> u128 {
        let mut active = self.started.elapsed();
        active = active.saturating_sub(self.pause_accumulated);
        if let Some(started) = self.pause_started {
            active = active.saturating_sub(started.elapsed());
        }
        active.as_millis()
    }

    fn progress_percent(&self) -> u16 {
        if self.total == 0 {
            return 100;
        }
        let done = self.next_index as f64;
        let in_flight = if self.current_hash.is_some() && !self.paused {
            0.4
        } else {
            0.0
        };
        ((done + in_flight) / self.total as f64 * 100.0).min(100.0) as u16
    }

    fn status_label(&self) -> &'static str {
        if self.finished {
            "complete"
        } else if self.stopped {
            "stopped"
        } else if self.paused {
            "paused"
        } else {
            "running"
        }
    }

    fn selected_display_index(&self) -> usize {
        self.table_state.selected().unwrap_or(0)
    }

    fn selected_row(&self) -> Option<&ClassifyRow> {
        if self.rows.is_empty() {
            return None;
        }
        let display_idx = self.selected_display_index().min(self.rows.len() - 1);
        let orig_idx = self.rows.len() - 1 - display_idx;
        self.rows.get(orig_idx)
    }

    fn copy_selected_hash(&mut self) {
        let message = match self.selected_row() {
            Some(row) => {
                if copy_text_to_clipboard(&row.hash) {
                    format!("Copied hash: {}", short_hash(&row.hash))
                } else {
                    eprintln!(
                        "fetch_wallet: copy hash (clipboard unavailable): {}",
                        row.hash
                    );
                    format!(
                        "Clipboard unavailable — full hash printed to terminal: {}",
                        short_hash(&row.hash)
                    )
                }
            }
            None => "No row selected".to_string(),
        };
        self.copy_notice = Some((Instant::now(), message));
        self.mark_dirty();
    }

    fn point_in_rect(&self, x: u16, y: u16, area: Rect) -> bool {
        x >= area.x
            && x < area.x.saturating_add(area.width)
            && y >= area.y
            && y < area.y.saturating_add(area.height)
    }

    /// Column index for a click inside the classification table (0 = #, 1 = tx_hash, …).
    fn table_column_at_x(&self, rel_x: u16) -> Option<usize> {
        const WIDTHS: [u16; 8] = [6, 22, 22, 14, 12, 14, 10, 14];
        const SPACING: u16 = 1;
        let mut x = 0u16;
        for (col, width) in WIDTHS.iter().enumerate() {
            if rel_x >= x && rel_x < x.saturating_add(*width) {
                return Some(col);
            }
            x = x.saturating_add(*width).saturating_add(SPACING);
        }
        if rel_x >= x {
            Some(6)
        } else {
            None
        }
    }

    /// Plain-text dump of the current session (header, all rows, summary) for clipboard export.
    fn format_snapshot(&self) -> String {
        use std::fmt::Write;

        let mut out = String::new();
        let _ = writeln!(out, "fetch_wallet classification snapshot");
        let _ = writeln!(out, "wallet: {}", self.wallet);
        let _ = writeln!(out, "status: {}", self.status_label());
        let _ = writeln!(
            out,
            "progress: {}/{} ({}%)",
            self.next_index,
            self.total,
            self.progress_percent()
        );
        let _ = writeln!(out, "elapsed_ms: {}", self.elapsed_ms());
        let _ = writeln!(
            out,
            "classified_rows: {}  unclassified: {}",
            self.rows.len(),
            self.unclassified_count
        );
        if let Some(hash) = &self.current_hash {
            let _ = writeln!(out, "in_progress_tx: {hash}");
        }
        if let Some(row) = self.selected_row() {
            let _ = writeln!(
                out,
                "selected_row: #{}  intent={}  tx={}",
                self.display_rows
                    .get(self.selected_display_index())
                    .map(|r| r.seq)
                    .unwrap_or(0),
                row.intent,
                row.hash
            );
        }
        let _ = writeln!(out);
        let _ = writeln!(out, "intent_summary:");
        if self.summary.is_empty() {
            let _ = writeln!(out, "  (none yet)");
        } else {
            let mut entries: Vec<_> = self.summary.iter().collect();
            entries.sort_by(|a, b| b.1.cmp(a.1).then_with(|| a.0.cmp(b.0)));
            for (intent, count) in entries {
                let _ = writeln!(out, "  {count:>5}  {intent}");
            }
        }
        let _ = writeln!(out);
        let _ = writeln!(out, "classifications (newest first):");
        let _ = writeln!(
            out,
            "#\ttx_hash\tintent\tstatus\tactor\tfee\treceived\tnet(tx)\tpriced\tflags\tmotifs\tfragments\twarnings\trefusals"
        );
        for row in self.display_rows.iter() {
            let full = self
                .rows
                .get(row.seq.saturating_sub(1))
                .map(|r| r)
                .unwrap_or_else(|| &self.rows[0]);
            let _ = writeln!(
                out,
                "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
                row.seq,
                full.hash,
                full.intent,
                full.intent_status,
                full.actor,
                full.fee_usd,
                full.received_usd,
                full.net_tx_usd,
                full.priced,
                full.flags,
                display_motifs(&full.motifs),
                full.fragments,
                full.warnings,
                full.refusals
            );
        }
        out
    }

    fn copy_full_snapshot(&mut self) {
        let text = self.format_snapshot();
        let rows = self.rows.len();
        let bytes = text.len();
        let message = if copy_text_to_clipboard(&text) {
            format!("Copied all ({rows} rows, {bytes} bytes)")
        } else {
            format!("Clipboard unavailable ({rows} rows, {bytes} bytes)")
        };
        self.copy_notice = Some((Instant::now(), message));
        self.mark_dirty();
    }

    fn tick_copy_notice(&mut self) {
        if let Some((started, _)) = &self.copy_notice {
            if started.elapsed() > Duration::from_secs(4) {
                self.copy_notice = None;
                self.mark_dirty();
            }
        }
    }

    fn checkpoint(&self) -> ClassifyCheckpoint {
        ClassifyCheckpoint {
            address: self.wallet.clone(),
            total: self.total,
            next_index: self.next_index,
            rows: self.rows.clone(),
            summary: self.summary.clone(),
            unclassified_count: self.unclassified_count,
        }
    }

    fn handle_mouse(&mut self, mouse: crossterm::event::MouseEvent) {
        if mouse.kind != MouseEventKind::Down(MouseButton::Left) {
            return;
        }
        if self.point_in_rect(mouse.column, mouse.row, self.selected_panel_area) {
            self.copy_selected_hash();
            return;
        }
        let area = self.table_area;
        if !self.point_in_rect(mouse.column, mouse.row, area) {
            return;
        }
        // Top border (1) + header row (1)
        let rel_y = mouse.row.saturating_sub(area.y + 2);
        let display_idx = self.table_state.offset() + rel_y as usize;
        if display_idx >= self.display_rows.len() {
            return;
        }
        self.set_selection(display_idx);
        let rel_x = mouse.column.saturating_sub(area.x);
        if self.table_column_at_x(rel_x) == Some(1) {
            self.copy_selected_hash();
        }
    }

    fn handle_key(&mut self, key: crossterm::event::KeyEvent) {
        if key.kind != KeyEventKind::Press {
            return;
        }
        match key.code {
            KeyCode::Char('q') => self.should_quit = true,
            KeyCode::Char('p') => {
                if !self.finished {
                    self.toggle_pause();
                }
            }
            KeyCode::Char(' ') => {
                if !self.finished {
                    self.toggle_pause();
                } else {
                    self.move_selection(1);
                }
            }
            KeyCode::Char('s') => {
                if !self.finished {
                    self.stopped = true;
                    self.paused = false;
                    self.clear_current();
                    self.mark_dirty();
                }
            }
            KeyCode::Char('g') | KeyCode::Home => {
                self.auto_follow = true;
                self.follow_latest();
                self.mark_dirty();
            }
            KeyCode::Up | KeyCode::Char('k') => self.move_selection(-1),
            KeyCode::Down | KeyCode::Char('j') => self.move_selection(1),
            KeyCode::PageUp => {
                let cur = self.table_state.selected().unwrap_or(0);
                self.set_selection(cur.saturating_sub(10));
            }
            KeyCode::PageDown => {
                let cur = self.table_state.selected().unwrap_or(0);
                let max = self.display_rows.len().saturating_sub(1);
                self.set_selection((cur + 10).min(max));
            }
            KeyCode::End => {
                let last = self.display_rows.len().saturating_sub(1);
                self.set_selection(last);
            }
            KeyCode::Char('c') | KeyCode::Char('y') => self.copy_selected_hash(),
            KeyCode::Char('a') | KeyCode::Char('A') => self.copy_full_snapshot(),
            KeyCode::Enter => self.copy_selected_hash(),
            _ => {}
        }
    }
}

fn copy_text_to_clipboard(text: &str) -> bool {
    #[cfg(target_os = "macos")]
    if try_pipe_copy("pbcopy", text) {
        return true;
    }
    try_arboard_copy(text) || try_platform_copy(text)
}

fn try_arboard_copy(text: &str) -> bool {
    arboard::Clipboard::new()
        .ok()
        .and_then(|mut clipboard| clipboard.set_text(text.to_string()).ok())
        .is_some()
}

fn try_platform_copy(text: &str) -> bool {
    #[cfg(target_os = "macos")]
    {
        if try_pipe_copy("pbcopy", text) {
            return true;
        }
    }
    #[cfg(target_os = "linux")]
    {
        if try_pipe_copy("xclip", text) || try_pipe_copy("xsel", text) {
            return true;
        }
    }
    let _ = text;
    false
}

fn try_pipe_copy(command: &str, text: &str) -> bool {
    let mut child = match Command::new(command).stdin(Stdio::piped()).spawn() {
        Ok(child) => child,
        Err(_) => return false,
    };
    let Some(stdin) = child.stdin.as_mut() else {
        return false;
    };
    if stdin.write_all(text.as_bytes()).is_err() {
        return false;
    }
    child
        .wait()
        .ok()
        .map(|status| status.success())
        .unwrap_or(false)
}

fn tx_hash_display_lines(hash: &str, width: u16) -> Vec<Line<'_>> {
    const LABEL: &str = "tx_hash ";
    let label_len = LABEL.len();
    let usable = width.saturating_sub(2).max(42) as usize;
    let first_line_chars = usable.saturating_sub(label_len);
    let hash_chars: Vec<char> = hash.chars().collect();
    if hash_chars.len() <= first_line_chars {
        return vec![Line::from(vec![
            Span::styled(LABEL, Style::new().fg(theme_muted())),
            Span::styled(hash, Style::new().fg(theme_accent())),
        ])];
    }
    let mut lines = Vec::new();
    let (first, rest) = hash_chars.split_at(first_line_chars);
    lines.push(Line::from(vec![
        Span::styled(LABEL, Style::new().fg(theme_muted())),
        Span::styled(
            first.iter().collect::<String>(),
            Style::new().fg(theme_accent()),
        ),
    ]));
    let indent = " ".repeat(label_len);
    for chunk in rest.chunks(usable.saturating_sub(label_len).max(20)) {
        lines.push(Line::from(vec![
            Span::raw(indent.clone()),
            Span::styled(
                chunk.iter().collect::<String>(),
                Style::new().fg(theme_accent()),
            ),
        ]));
    }
    lines
}

fn theme_border_running() -> Color {
    Color::Rgb(72, 108, 140)
}
fn theme_border_done() -> Color {
    Color::Rgb(72, 140, 108)
}
fn theme_border_paused() -> Color {
    Color::Rgb(140, 120, 72)
}
fn theme_accent() -> Color {
    Color::Rgb(120, 180, 220)
}
fn theme_muted() -> Color {
    Color::Rgb(110, 118, 130)
}
fn theme_text() -> Color {
    Color::Rgb(210, 214, 222)
}

fn short_hash(hash: &str) -> String {
    let h = hash.strip_prefix("0x").unwrap_or(hash);
    if h.len() <= 18 {
        return format!("0x{h}");
    }
    format!("0x{}…{}", &h[..10], &h[h.len() - 6..])
}

fn intent_style(intent: &str) -> Style {
    if intent.starts_with("error:") {
        Style::new().fg(Color::Rgb(220, 100, 100))
    } else if intent.contains("Arbitrage") {
        Style::new()
            .fg(Color::Rgb(100, 200, 140))
            .add_modifier(Modifier::BOLD)
    } else if intent == "UnknownComplexFlow" || intent == "unclassified" {
        Style::new().fg(Color::Rgb(200, 170, 90))
    } else {
        Style::new().fg(Color::Rgb(130, 190, 220))
    }
}

fn number_style(value: &str) -> Style {
    let trimmed = value.trim();
    if trimmed == "—" || trimmed == "unpriced" {
        Style::new().fg(Color::Rgb(210, 170, 90))
    } else if trimmed.starts_with("$-") || trimmed.starts_with("-$") || trimmed.starts_with('-') {
        Style::new()
            .fg(Color::Rgb(230, 110, 110))
            .add_modifier(Modifier::BOLD)
    } else if trimmed.starts_with('$') || trimmed.starts_with('+') {
        Style::new()
            .fg(Color::Rgb(100, 210, 145))
            .add_modifier(Modifier::BOLD)
    } else if trimmed == "err" {
        Style::new().fg(Color::Rgb(220, 100, 100))
    } else {
        Style::new().fg(theme_text())
    }
}

fn border_color(app: &App) -> Color {
    if app.finished {
        theme_border_done()
    } else if app.paused || app.stopped {
        theme_border_paused()
    } else {
        theme_border_running()
    }
}

fn draw(frame: &mut Frame, app: &mut App) {
    app.tick_copy_notice();
    let area = frame.area();
    let layout = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(6),
            Constraint::Min(10),
            Constraint::Length(12),
            Constraint::Length(6),
            Constraint::Length(1),
        ])
        .split(area);

    draw_header(frame, app, layout[0]);
    draw_table(frame, app, layout[1]);
    draw_selected_tx(frame, app, layout[2]);
    draw_summary(frame, app, layout[3]);
    draw_footer(frame, app, layout[4]);
}

fn draw_header(frame: &mut Frame, app: &App, area: Rect) {
    let border = border_color(app);
    let title = format!(" fetch_wallet · {} ", app.status_label());

    let gauge = Gauge::default()
        .block(
            Block::default()
                .borders(Borders::ALL)
                .border_style(Style::new().fg(border))
                .title(title.bold().fg(theme_text())),
        )
        .gauge_style(
            Style::new()
                .fg(if app.finished {
                    theme_border_done()
                } else if app.paused {
                    theme_border_paused()
                } else {
                    theme_accent()
                })
                .bg(Color::Rgb(32, 34, 42)),
        )
        .percent(app.progress_percent())
        .label(format!(
            "{}%  ·  {}/{} classified",
            app.progress_percent(),
            app.next_index,
            app.total
        ));

    frame.render_widget(gauge, Rect { height: 3, ..area });

    let detail = if app.finished {
        Line::from(format!(
            "Done · {} txs · {} unclassified · {} ms",
            app.rows.len(),
            app.unclassified_count,
            app.elapsed_ms()
        ))
    } else if app.stopped {
        Line::from(format!(
            "Stopped · checkpoint saved · resume: --resume-classify · {} ms",
            app.elapsed_ms()
        ))
    } else if app.paused {
        Line::from(format!(
            "Paused at {}/{} · p resume",
            app.next_index, app.total
        ))
    } else if let Some(hash) = &app.current_hash {
        Line::from(format!(
            "Classifying {} (#{}/{})",
            short_hash(hash),
            app.next_index + 1,
            app.total
        ))
    } else {
        Line::from("Starting…")
    };

    frame.render_widget(
        Paragraph::new(vec![
            Line::from(Span::styled(
                format!("Wallet {}", short_hash(&app.wallet)),
                Style::new().fg(theme_muted()),
            )),
            detail,
        ]),
        Rect {
            x: area.x + 2,
            y: area.y + 3,
            width: area.width.saturating_sub(4),
            height: 2,
        },
    );
}

fn draw_table(frame: &mut Frame, app: &mut App, area: Rect) {
    let border = border_color(app);
    let count = app.display_rows.len();
    let title = format!(" Classifications · newest first · {count} rows ");

    let header = Row::new(vec![
        "#", "tx_hash", "intent", "actor", "fee", "net(tx)", "priced", "flags",
    ])
    .style(
        Style::new()
            .fg(theme_text())
            .add_modifier(Modifier::BOLD)
            .bg(Color::Rgb(30, 34, 44)),
    );

    let selected = app.table_state.selected().unwrap_or(0);
    let table_rows: Vec<Row> = app
        .display_rows
        .iter()
        .enumerate()
        .map(|(display_idx, row)| {
            let is_selected = display_idx == selected;
            let is_newest = display_idx == 0 && !app.finished;
            let base = if is_selected {
                Style::new()
                    .bg(Color::Rgb(42, 56, 76))
                    .fg(theme_text())
                    .add_modifier(Modifier::BOLD)
            } else if is_newest {
                stripe_style(display_idx, true)
            } else {
                stripe_style(display_idx, false)
            };
            Row::new(vec![
                Cell::from(format!("{:>4}", row.seq)),
                Cell::from(row.hash_short.as_str()),
                Cell::from(row.intent.as_str()).style(intent_style(&row.intent)),
                Cell::from(row.actor_short.as_str()),
                Cell::from(row.fee_usd.as_str()).style(number_style(&row.fee_usd)),
                Cell::from(row.net_tx_usd.as_str()).style(number_style(&row.net_tx_usd)),
                Cell::from(row.priced.as_str()),
                Cell::from(row.flags.as_str()),
            ])
            .style(base)
        })
        .collect();

    app.table_body_rows = area.height.saturating_sub(3);

    let widths = [
        Constraint::Length(6),
        Constraint::Length(22),
        Constraint::Length(22),
        Constraint::Length(14),
        Constraint::Length(12),
        Constraint::Length(14),
        Constraint::Length(10),
        Constraint::Min(14),
    ];

    let table = Table::new(table_rows, widths)
        .header(header)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title(title)
                .border_style(Style::new().fg(border)),
        )
        .column_spacing(1);

    let table_area = area.inner(Margin {
        vertical: 0,
        horizontal: 0,
    });
    app.table_area = table_area;
    frame.render_stateful_widget(table, table_area, &mut app.table_state);

    if app.display_rows.len() > 4 {
        frame.render_stateful_widget(
            Scrollbar::new(ScrollbarOrientation::VerticalRight)
                .thumb_symbol("█")
                .track_symbol(Some("┊")),
            table_area.inner(Margin {
                vertical: 1,
                horizontal: 0,
            }),
            &mut app.scroll_state,
        );
    }
}

fn stripe_style(display_index: usize, emphasize: bool) -> Style {
    let base = if display_index % 2 == 0 {
        Style::new().bg(Color::Rgb(22, 24, 30))
    } else {
        Style::new().bg(Color::Rgb(18, 20, 26))
    };
    if emphasize {
        base.fg(theme_text())
    } else {
        base.fg(theme_muted())
    }
}

fn draw_selected_tx(frame: &mut Frame, app: &mut App, area: Rect) {
    app.selected_panel_area = area;
    let border = border_color(app);
    let inner_width = area.width.saturating_sub(4);
    let mut lines: Vec<Line> = Vec::new();

    if let Some(row) = app.selected_row() {
        let display_idx = app.selected_display_index();
        let seq = app
            .display_rows
            .get(display_idx)
            .map(|r| r.seq)
            .unwrap_or(0);
        lines.push(Line::from(vec![
            Span::styled("Row ", Style::new().fg(theme_muted())),
            Span::styled(format!("#{seq}"), Style::new().fg(theme_accent()).bold()),
            Span::styled("  intent ", Style::new().fg(theme_muted())),
            Span::styled(row.intent.as_str(), intent_style(&row.intent)),
            Span::styled("  status ", Style::new().fg(theme_muted())),
            Span::styled(row.intent_status.as_str(), Style::new().fg(theme_text())),
        ]));
        lines.extend(tx_hash_display_lines(&row.hash, inner_width));
        lines.push(Line::from(vec![
            Span::styled("Block ", Style::new().fg(theme_muted())),
            Span::styled(row.block_number.to_string(), Style::new().fg(theme_text())),
            Span::styled("  reverted ", Style::new().fg(theme_muted())),
            Span::styled(row.reverted.to_string(), Style::new().fg(theme_text())),
            Span::styled("  priced ", Style::new().fg(theme_muted())),
            Span::styled(row.priced.as_str(), Style::new().fg(theme_text())),
            Span::styled("  flags ", Style::new().fg(theme_muted())),
            Span::styled(row.flags.as_str(), Style::new().fg(theme_accent())),
        ]));
        lines.push(Line::from(vec![
            Span::styled("Actor ", Style::new().fg(theme_muted())),
            Span::styled(row.actor.as_str(), Style::new().fg(theme_text())),
        ]));
        lines.push(Line::from(vec![
            Span::styled("Signer ", Style::new().fg(theme_muted())),
            Span::styled(row.signer.as_str(), Style::new().fg(theme_text())),
        ]));
        lines.push(Line::from(vec![
            Span::styled("Fee ", Style::new().fg(theme_muted())),
            Span::styled(row.fee_usd.as_str(), number_style(&row.fee_usd)),
            Span::styled("  Received ", Style::new().fg(theme_muted())),
            Span::styled(row.received_usd.as_str(), number_style(&row.received_usd)),
            Span::styled("  Net(tx) ", Style::new().fg(theme_muted())),
            Span::styled(row.net_tx_usd.as_str(), number_style(&row.net_tx_usd)),
            Span::styled("  Gas wei ", Style::new().fg(theme_muted())),
            Span::styled(row.gas_native.as_str(), Style::new().fg(theme_text())),
        ]));
        lines.push(Line::from(vec![
            Span::styled("Motifs ", Style::new().fg(theme_muted())),
            Span::styled(display_motifs(&row.motifs), Style::new().fg(theme_text())),
        ]));
        lines.push(Line::from(vec![
            Span::styled("Fragments ", Style::new().fg(theme_muted())),
            Span::styled(row.fragments.as_str(), Style::new().fg(theme_text())),
        ]));
        if !row.unpriced_assets.is_empty() {
            lines.push(Line::from(vec![
                Span::styled("Unpriced ", Style::new().fg(theme_muted())),
                Span::styled(
                    row.unpriced_assets.as_str(),
                    Style::new().fg(theme_border_paused()),
                ),
            ]));
        }
        if !row.warnings.is_empty() {
            lines.push(Line::from(vec![
                Span::styled("Warnings ", Style::new().fg(theme_muted())),
                Span::styled(
                    row.warnings.as_str(),
                    Style::new().fg(theme_border_paused()),
                ),
            ]));
        }
        if !row.refusals.is_empty() {
            lines.push(Line::from(vec![
                Span::styled("Refusals ", Style::new().fg(theme_muted())),
                Span::styled(
                    row.refusals.as_str(),
                    Style::new().fg(theme_border_paused()),
                ),
            ]));
        }
    } else if let Some(hash) = &app.current_hash {
        lines.push(Line::from(Span::styled(
            "In progress",
            Style::new().fg(theme_muted()),
        )));
        lines.extend(tx_hash_display_lines(hash, inner_width));
    } else {
        lines.push(Line::from(Span::styled(
            "↑↓ select · c copies hash · a copies full report",
            Style::new().fg(theme_muted()),
        )));
    }

    let block_title = if app
        .copy_notice
        .as_ref()
        .is_some_and(|(_, m)| m.starts_with("Copied"))
    {
        " Selected · copied "
    } else {
        " Selected transaction "
    };

    frame.render_widget(
        Paragraph::new(lines).block(
            Block::default()
                .borders(Borders::ALL)
                .title(block_title)
                .border_style(Style::new().fg(border)),
        ),
        area,
    );
}

fn draw_summary(frame: &mut Frame, app: &App, area: Rect) {
    let mut lines: Vec<Line> = Vec::new();
    if app.summary.is_empty() {
        lines.push(Line::from(Span::styled(
            "Intent counts appear as rows complete.",
            Style::new().fg(theme_muted()),
        )));
    } else {
        let mut entries: Vec<_> = app.summary.iter().collect();
        entries.sort_by(|a, b| b.1.cmp(a.1).then_with(|| a.0.cmp(b.0)));
        for (intent, count) in entries.into_iter().take(5) {
            lines.push(Line::from(vec![
                Span::styled(
                    format!("{count:>5}  "),
                    Style::new().fg(theme_accent()).bold(),
                ),
                Span::styled(intent.as_str(), intent_style(intent)),
            ]));
        }
        if app.summary.len() > 5 {
            lines.push(Line::from(Span::styled(
                format!("  +{} more", app.summary.len() - 5),
                Style::new().fg(theme_muted()),
            )));
        }
    }

    frame.render_widget(
        Paragraph::new(lines).block(
            Block::default()
                .borders(Borders::ALL)
                .title(" Intent summary ")
                .border_style(Style::new().fg(border_color(app))),
        ),
        area,
    );
}

fn draw_footer(frame: &mut Frame, app: &App, area: Rect) {
    let help = if app.finished {
        "↑↓ · c/⏎ copy hash · click tx_hash · q quit"
    } else {
        "↑↓ · c/⏎ copy hash · click tx_hash · p pause · s stop · g newest · q quit"
    };
    let follow = if app.auto_follow {
        Span::styled(" follow ", Style::new().fg(theme_border_done()))
    } else {
        Span::styled(" follow ", Style::new().fg(theme_muted()))
    };
    let mut spans = vec![follow, Span::styled(help, Style::new().fg(theme_muted()))];
    if let Some((_, msg)) = &app.copy_notice {
        spans.push(Span::styled(" │ ", Style::new().fg(theme_muted())));
        let style = if msg.starts_with("Copied") {
            Style::new().fg(theme_border_done())
        } else {
            Style::new().fg(theme_border_paused())
        };
        spans.push(Span::styled(msg.as_str(), style));
    }
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}

fn draw_frame(terminal: &mut ratatui::DefaultTerminal, app: &mut App) -> io::Result<()> {
    terminal.draw(|frame| draw(frame, app))?;
    app.last_draw = Instant::now();
    app.dirty = false;
    Ok(())
}

/// Process pending input; redraw when dirty (throttled unless `force`).
fn ui_poll(
    terminal: &mut ratatui::DefaultTerminal,
    app: &mut App,
    wait: Duration,
    force: bool,
) -> io::Result<()> {
    let deadline = Instant::now() + wait;
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            break;
        }
        if event::poll(remaining.min(Duration::from_millis(16)))? {
            match event::read()? {
                Event::Key(key) => app.handle_key(key),
                Event::Mouse(mouse) => app.handle_mouse(mouse),
                _ => {}
            }
        } else {
            break;
        }
    }

    let should_draw = force || (app.dirty && app.last_draw.elapsed() >= DRAW_INTERVAL);
    if should_draw {
        draw_frame(terminal, app)?;
    }
    Ok(())
}

async fn classify_with_tui(
    terminal: &mut ratatui::DefaultTerminal,
    wallet: &str,
    to_classify: &[WalletTxRef],
    provider: &impl ChainProvider,
    registry: &RegistryResolverImpl,
    rpc_url: &str,
    chain_id: ChainId,
    resume: bool,
    checkpoint_path: &Path,
    verbose: bool,
) -> anyhow::Result<ClassifyRunResult> {
    let checkpoint = if resume {
        load_classify_checkpoint(checkpoint_path)?
            .filter(|cp| cp.address == wallet && cp.total == to_classify.len())
    } else {
        None
    };

    let mut app = App::new(wallet, to_classify.len(), checkpoint);
    ui_poll(terminal, &mut app, Duration::ZERO, true)?;

    while app.next_index < to_classify.len() {
        ui_poll(terminal, &mut app, Duration::from_millis(50), false)?;

        if app.should_quit {
            break;
        }
        if app.stopped {
            save_classify_checkpoint(checkpoint_path, &app.checkpoint())?;
            break;
        }

        while app.paused && !app.should_quit && !app.stopped {
            ui_poll(terminal, &mut app, Duration::from_millis(50), false)?;
        }
        if app.should_quit || app.stopped {
            if app.stopped {
                save_classify_checkpoint(checkpoint_path, &app.checkpoint())?;
            }
            break;
        }

        let tx = &to_classify[app.next_index];
        app.set_current(&tx.hash);
        ui_poll(terminal, &mut app, Duration::ZERO, true)?;

        let tx_hash: B256 = tx
            .hash
            .parse()
            .with_context(|| format!("invalid tx hash {}", tx.hash))?;
        let n = app.next_index + 1;
        let on_stage: Option<&(dyn Fn(&'static str) + Send + Sync)> =
            if verbose { Some(&verbose_stage) } else { None };
        if verbose {
            progress_step(format!(
                "[{n}/{}] {} block={}",
                app.total,
                short_hash(&tx.hash),
                tx.block_number
            ));
        }
        let started = Instant::now();
        let ctx = WalletRowContext {
            wallet_address: wallet.to_string(),
            tx_index: app.next_index as u32,
        };
        let outcome = classify_transaction(
            provider, registry, rpc_url, tx_hash, chain_id, ctx, on_stage,
        )
        .await;
        if verbose {
            let status = if outcome.unclassified {
                "unclassified"
            } else {
                "ok"
            };
            progress(format!(
                "[{n}/{}] {} intent={} status={status} {}ms",
                app.total,
                short_hash(&tx.hash),
                outcome.row.intent_label,
                started.elapsed().as_millis()
            ));
        }

        app.clear_current();
        app.push_row(ClassifyRow::from(outcome.row), outcome.unclassified);
        ui_poll(terminal, &mut app, Duration::ZERO, true)?;
    }

    let stopped_early = app.stopped || (app.should_quit && app.next_index < to_classify.len());
    if app.next_index >= to_classify.len() {
        app.finished = true;
        app.clear_current();
        delete_classify_checkpoint(checkpoint_path).ok();
    } else if app.should_quit && !app.stopped {
        save_classify_checkpoint(checkpoint_path, &app.checkpoint())?;
    }

    app.mark_dirty();
    while !app.should_quit {
        ui_poll(terminal, &mut app, Duration::from_millis(50), false)?;
    }

    let elapsed_ms = app.elapsed_ms();
    Ok(ClassifyRunResult {
        rows: app.rows,
        summary: app.summary,
        unclassified_count: app.unclassified_count,
        elapsed_ms,
        stopped_early,
    })
}

async fn classify_plain(
    wallet: &str,
    to_classify: &[WalletTxRef],
    provider: &impl ChainProvider,
    registry: &RegistryResolverImpl,
    rpc_url: &str,
    chain_id: ChainId,
    verbose: bool,
) -> anyhow::Result<ClassifyRunResult> {
    let started = Instant::now();
    let mut summary: BTreeMap<String, usize> = BTreeMap::new();
    let mut unclassified_count = 0usize;
    let mut rows: Vec<ClassifyRow> = Vec::with_capacity(to_classify.len());
    let total = to_classify.len();
    progress_phase(format!("classify transactions (0/{total})"));

    for (index, tx) in to_classify.iter().enumerate() {
        let tx_hash: B256 = tx
            .hash
            .parse()
            .with_context(|| format!("invalid tx hash {}", tx.hash))?;
        let n = index + 1;
        let on_stage: Option<&(dyn Fn(&'static str) + Send + Sync)> =
            if verbose { Some(&verbose_stage) } else { None };
        if verbose {
            progress_step(format!(
                "[{n}/{total}] {} block={}",
                short_hash(&tx.hash),
                tx.block_number
            ));
        }
        let tx_started = Instant::now();
        let ctx = WalletRowContext {
            wallet_address: wallet.to_string(),
            tx_index: index as u32,
        };
        let outcome = classify_transaction(
            provider, registry, rpc_url, tx_hash, chain_id, ctx, on_stage,
        )
        .await;
        if outcome.unclassified {
            unclassified_count += 1;
        }
        *summary.entry(outcome.row.intent.clone()).or_default() += 1;
        let status = if outcome.unclassified {
            "unclassified"
        } else {
            "ok"
        };
        progress(format!(
            "[{n}/{total}] {} block={} intent={} status={status} {}ms",
            short_hash(&tx.hash),
            tx.block_number,
            outcome.row.intent_label,
            tx_started.elapsed().as_millis()
        ));
        rows.push(ClassifyRow::from(outcome.row));
    }

    let elapsed_ms = started.elapsed().as_millis();
    print_classify_table(&rows);
    print_summary_table(&summary, rows.len(), unclassified_count, elapsed_ms);

    Ok(ClassifyRunResult {
        rows,
        summary,
        unclassified_count,
        elapsed_ms,
        stopped_early: false,
    })
}

pub async fn run_classification(
    wallet: &str,
    to_classify: &[WalletTxRef],
    provider: &impl ChainProvider,
    registry: &RegistryResolverImpl,
    rpc_url: &str,
    chain_id: ChainId,
    resume_classify: bool,
    verbose: bool,
) -> anyhow::Result<ClassifyRunResult> {
    let checkpoint_path = classify_checkpoint_path(wallet);
    if resume_classify {
        if let Some(cp) = load_classify_checkpoint(&checkpoint_path)? {
            if cp.address != wallet {
                anyhow::bail!("checkpoint address mismatch");
            }
            if cp.total != to_classify.len() {
                anyhow::bail!(
                    "checkpoint was for {} txs but current list has {} — re-run without --resume-classify or refresh with same limit",
                    cp.total,
                    to_classify.len()
                );
            }
        }
    }

    let use_tui = io::stdout().is_terminal();
    if use_tui {
        let mut terminal = ratatui::init();
        let result = classify_with_tui(
            &mut terminal,
            wallet,
            to_classify,
            provider,
            registry,
            rpc_url,
            chain_id,
            resume_classify,
            &checkpoint_path,
            verbose,
        )
        .await;
        ratatui::restore();
        result
    } else {
        classify_plain(
            wallet,
            to_classify,
            provider,
            registry,
            rpc_url,
            chain_id,
            verbose,
        )
        .await
    }
}
