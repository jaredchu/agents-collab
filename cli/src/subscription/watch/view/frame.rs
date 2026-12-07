use crossterm::{
    cursor::MoveTo,
    queue,
    style::{Attribute, Color, Print, SetAttribute, SetBackgroundColor, SetForegroundColor},
    terminal::{Clear, ClearType},
};
use std::io;

// Two 38-column card interiors (including padding) plus three borders.
pub(super) const TWO_COLUMN_WIDTH: usize = 79;
pub(super) const INLINE_GAP: usize = 1;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Ink {
    Plain,
    Accent(Color),
    Meter(Color),
    Muted,
    Track,
    Banner,
    Title,
}

pub(super) struct Span {
    text: String,
    ink: Ink,
}

impl Span {
    pub(super) fn new(text: impl Into<String>, ink: Ink) -> Self {
        Self {
            text: text.into(),
            ink,
        }
    }

    fn width(&self) -> usize {
        self.text.chars().count()
    }
}

pub(super) type Row = Vec<Span>;

fn width(row: &Row) -> usize {
    row.iter().map(Span::width).sum()
}

pub(super) fn clean(text: &str) -> String {
    // Provider data must never be able to emit its own terminal controls.
    text.chars()
        .map(|ch| {
            if ch == ' ' || ch.is_ascii_graphic() {
                ch
            } else {
                '?'
            }
        })
        .collect()
}

pub(super) fn truncate(text: &str, space: usize) -> String {
    let mut text = clean(text);
    if text.len() > space {
        text.truncate(space.saturating_sub(3));
        text.push_str(&"..."[..space.min(3)]);
    }
    text
}

pub(super) fn wrap(text: &str, space: usize) -> Vec<String> {
    let text = clean(text);
    let mut remaining = text.as_str();
    let mut lines = Vec::new();
    while remaining.len() > space {
        let split = remaining[..space]
            .rfind(' ')
            .filter(|&index| index > 0)
            .unwrap_or(space);
        let (line, rest) = remaining.split_at(split);
        lines.push(line.trim_end().to_owned());
        remaining = rest.trim_start();
    }
    lines.push(remaining.to_owned());
    lines
}

fn pad(row: &mut Row, size: usize, ink: Ink) {
    let extra = size.saturating_sub(width(row));
    if extra > 0 {
        row.push(Span::new(" ".repeat(extra), ink));
    }
}

pub(super) fn align(size: usize, mut left: Row, mut right: Row) -> Vec<Row> {
    if width(&left) + width(&right) + INLINE_GAP <= size {
        pad(&mut left, size - width(&right), Ink::Plain);
        left.append(&mut right);
        vec![left]
    } else {
        fit(left, size)
            .into_iter()
            .chain(fit(right, size))
            .collect()
    }
}

fn fit(row: Row, size: usize) -> Vec<Row> {
    if width(&row) <= size {
        return vec![row];
    }
    // An overlong string can only occur when a single body segment is stacked.
    row.into_iter()
        .flat_map(|span| {
            wrap(&span.text, size)
                .into_iter()
                .map(move |text| vec![Span::new(text, span.ink)])
        })
        .collect()
}

pub(super) fn banner(size: usize, delay: u64) -> Row {
    let mut banner = vec![Span::new("Subscription status", Ink::Title)];
    let delay = Span::new(format!("Refresh delay {delay}s"), Ink::Banner);
    if width(&banner) + delay.width() + INLINE_GAP <= size {
        pad(&mut banner, size - delay.width(), Ink::Banner);
        banner.push(delay);
    } else {
        pad(&mut banner, size, Ink::Banner);
    }
    banner
}

pub(super) fn grid<T>(
    panels: &[T],
    size: usize,
    contents: impl Fn(&T, usize) -> Vec<Row>,
) -> Vec<Row> {
    let two_columns = size >= TWO_COLUMN_WIDTH;
    let columns = if two_columns { 2 } else { 1 };
    let interior = size - columns - 1;
    let left_width = interior / columns;
    let right_width = interior - left_width;
    let border = |left, joint, right| {
        let mut text = format!("{left}{}", "─".repeat(left_width));
        if two_columns {
            text.push(joint);
            text.push_str(&"─".repeat(right_width));
        }
        text.push(right);
        vec![Span::new(text, Ink::Muted)]
    };
    let append_cell = |row: &mut Row, mut cell: Row, cell_width| {
        row.push(Span::new(" ", Ink::Plain));
        pad(&mut cell, cell_width, Ink::Plain);
        row.append(&mut cell);
        row.push(Span::new(" │", Ink::Muted));
    };
    let left_content_width = left_width - 2;
    let right_content_width = right_width.saturating_sub(2);
    let mut grid = Vec::new();

    for pair in panels.chunks(columns) {
        grid.push(if grid.is_empty() {
            border('╭', '┬', '╮')
        } else {
            border('├', '┼', '┤')
        });
        let mut left = contents(&pair[0], left_content_width).into_iter();
        let mut right = pair
            .get(1)
            .map_or_else(Vec::new, |panel| contents(panel, right_content_width))
            .into_iter();
        let height = left.len().max(right.len());
        for _ in 0..height {
            let mut row = vec![Span::new("│", Ink::Muted)];
            append_cell(
                &mut row,
                left.next().unwrap_or_default(),
                left_content_width,
            );
            if two_columns {
                append_cell(
                    &mut row,
                    right.next().unwrap_or_default(),
                    right_content_width,
                );
            }
            grid.push(row);
        }
    }
    if !grid.is_empty() {
        grid.push(border('╰', '┴', '╯'));
    }
    grid
}

const BACKGROUND: Color = Color::AnsiValue(235);

fn apply(out: &mut Vec<u8>, ink: Ink) -> io::Result<()> {
    let (fg, bg) = match ink {
        Ink::Plain => (Color::AnsiValue(255), BACKGROUND),
        Ink::Accent(fg) | Ink::Meter(fg) => (fg, BACKGROUND),
        Ink::Muted => (Color::AnsiValue(247), BACKGROUND),
        Ink::Track => (Color::AnsiValue(242), BACKGROUND),
        Ink::Banner | Ink::Title => (Color::White, Color::AnsiValue(24)),
    };
    queue!(
        out,
        SetBackgroundColor(bg),
        SetForegroundColor(fg),
        SetAttribute(if matches!(ink, Ink::Accent(_) | Ink::Title) {
            Attribute::Bold
        } else {
            Attribute::NormalIntensity
        })
    )
}

pub(super) fn paint<'a>(
    size: usize,
    rows: impl Iterator<Item = &'a Row>,
    color: bool,
) -> io::Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut current_ink = Ink::Plain;
    if color {
        apply(&mut out, current_ink)?;
    }
    queue!(out, Clear(ClearType::All))?;
    for (y, row) in rows.enumerate() {
        if row.is_empty() {
            continue;
        }
        queue!(out, MoveTo(0, y as u16))?;
        let mut available = size;
        for span in row {
            if available == 0 {
                break;
            }
            let count = span.width();
            if count == 0 {
                continue;
            }
            if color && current_ink != span.ink {
                current_ink = span.ink;
                apply(&mut out, current_ink)?;
            }
            let end = span
                .text
                .char_indices()
                .nth(available)
                .map_or(span.text.len(), |(i, _)| i);
            queue!(out, Print(&span.text[..end]))?;
            available = available.saturating_sub(count);
        }
    }
    if color {
        queue!(out, SetAttribute(Attribute::Reset))?;
    }
    Ok(out)
}
