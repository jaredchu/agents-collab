use crossterm::{
    cursor::MoveTo,
    queue,
    style::{Attribute, Color, Print, SetAttribute, SetBackgroundColor, SetForegroundColor},
    terminal::{Clear, ClearType},
};
use std::io;

pub(super) const TWO_COLUMN_WIDTH: usize = 86;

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
    if width(&left) + width(&right) + 2 <= size {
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
    let mut banner = vec![Span::new("  Subscription status", Ink::Title)];
    let delay = Span::new(format!("Refresh delay {delay}s  "), Ink::Banner);
    if width(&banner) + delay.width() + 2 <= size {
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
    const GUTTER: usize = 2;
    let columns = if size >= TWO_COLUMN_WIDTH { 2 } else { 1 };
    let left = if columns == 2 {
        (size - GUTTER) / 2
    } else {
        size
    };
    let right = size - left - if columns == 2 { GUTTER } else { 0 };
    let mut grid = Vec::new();

    for pair in panels.chunks(columns) {
        if !grid.is_empty() {
            grid.push(Vec::new());
        }
        let first = contents(&pair[0], left - 4);
        if let Some(second) = pair.get(1) {
            let second = contents(second, right - 4);
            let height = first.len().max(second.len());
            let first = card(first, left, height);
            let second = card(second, right, height);
            grid.extend(first.into_iter().zip(second).map(|(mut a, mut b)| {
                a.push(Span::new(" ".repeat(GUTTER), Ink::Plain));
                a.append(&mut b);
                a
            }));
        } else {
            let height = first.len();
            grid.extend(card(first, left, height));
        }
    }
    grid
}

fn card(body: Vec<Row>, size: usize, height: usize) -> Vec<Row> {
    let border = |a, b| {
        vec![Span::new(
            format!("{a}{}{b}", "─".repeat(size - 2)),
            Ink::Muted,
        )]
    };
    let missing = height - body.len();
    let contents = body.into_iter().chain((0..missing).map(|_| Vec::new()));
    let mut rows = vec![border('╭', '╮')];
    for mut inside in contents {
        pad(&mut inside, size - 4, Ink::Plain);
        let mut row = vec![Span::new("│ ", Ink::Muted)];
        row.append(&mut inside);
        row.push(Span::new(" │", Ink::Muted));
        rows.push(row);
    }
    rows.push(border('╰', '╯'));
    rows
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
