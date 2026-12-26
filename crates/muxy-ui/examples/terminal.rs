#[path = "terminal/host.rs"]
mod host;
#[path = "terminal/source.rs"]
mod source;

use muxy_ui::runtime::px;
use muxy_ui::terminal::GridSource;
use source::Buffer;
use std::io::{self, Write};

fn main() -> io::Result<()> {
    if std::env::args().any(|arg| arg == "--window") {
        show();
        return Ok(());
    }
    let source = Buffer {
        host: (),
        rows: vec![
            vec!["history".into()],
            vec!["cargo ".into(), "build".into()],
            vec!["finished".into()],
        ],
        ghosts: Vec::new(),
        selected: Some((1, 6..11)),
    };
    let frame = source.visible(0, 2, px(-4.0));
    let mut out = io::stdout().lock();
    for row in frame.rows() {
        let mut column = 0;
        for run in row.runs {
            let end = column + source.run_width(run);
            if row
                .selected
                .as_ref()
                .is_some_and(|s| s.start < end && column < s.end)
            {
                writeln!(
                    out,
                    "Row {} selected “{}”",
                    row.offset,
                    source.run_text(run)
                )?;
            }
            column = end;
        }
    }
    Ok(())
}

fn show() {
    use muxy_ui::runtime::{AppContext, WindowOptions, application};
    application().run(|cx| {
        cx.on_window_closed(|cx, _| cx.quit()).detach();
        let open = cx.open_window(WindowOptions::default(), |window, cx| {
            cx.new(|cx| host::Demo::new(window, cx))
        });
        cx.spawn(async move |cx| {
            if let Err(error) = open.await {
                let _ = writeln!(io::stderr(), "{error}");
                cx.update(|cx| cx.quit());
            }
        })
        .detach();
        cx.activate(true);
    });
}
