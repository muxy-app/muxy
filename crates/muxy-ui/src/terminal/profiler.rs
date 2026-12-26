#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProfileSpan {
    TerminalRender,
    TerminalPrepaint,
    TerminalPrepare,
    TerminalPaint,
    NativeScrollSync,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Counter {
    RowCacheHit,
    RowCacheMiss,
    PaintQuads,
    PaintDots,
    PaintPaths,
    PaintLayers,
}

pub trait TerminalProfiler {
    type Span;

    fn span(metric: ProfileSpan) -> Self::Span;
    fn count(metric: Counter, amount: usize);
    fn bypass_row_cache() -> bool;
}

impl TerminalProfiler for () {
    type Span = ();

    fn span(_: ProfileSpan) {}

    fn count(_: Counter, _: usize) {}

    fn bypass_row_cache() -> bool {
        false
    }
}
