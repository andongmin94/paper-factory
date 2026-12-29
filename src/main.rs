mod agent;
mod assistant;
mod autonomy;
mod checks;
mod compile;
mod convergence;
mod document;
mod drafting;
mod events;
mod highlight;
mod journal;
mod latex;
mod markdown;
mod pdf;
mod preview;
mod project;
mod research;
mod research_window;
mod scholar;
#[cfg(all(test, windows))]
mod test_window;
mod thinktank;
mod toolchain;
mod trend;
// The installed preset and recipes carry optional pieces this app does not use.
#[allow(dead_code, unused_imports)]
mod ui;
mod workspace;

use gpui::{
    AppContext as _, KeyBinding, Styled as _, TitlebarOptions, WindowBounds, WindowOptions, px,
    size,
};
use gpui_deck::Root;

use workspace::{
    AskAgent, Compile, Manuscript, NewPaper, Open, OpenFolder, Save, SaveAs, Workspace, ZoomIn,
    ZoomOut, ZoomToFit,
};

/// A shortcut on the platform's primary modifier key.
macro_rules! key {
    ($keys:literal) => {
        if cfg!(target_os = "macos") {
            concat!("cmd-", $keys)
        } else {
            concat!("ctrl-", $keys)
        }
    };
}

fn main() {
    let mut args = std::env::args_os().skip(1).peekable();
    if args.next_if(|arg| arg == "--publication").is_some() {
        let result = toolchain::prepare().and_then(|tools| {
            let bundle = args.peek().is_some_and(|arg| arg == "bundle");
            let script = if bundle {
                "submission_support.py"
            } else {
                "think_tank.py"
            };
            Ok(tools
                .script(script)
                .args(args)
                .status()?
                .code()
                .unwrap_or(2))
        });
        std::process::exit(result.unwrap_or_else(|err| {
            eprintln!("{err:#}");
            2
        }));
    }
    if args.next_if(|arg| arg == "--journal").is_some() {
        if let Err(error) = journal::cli(args.collect()) {
            eprintln!("{error:#}");
            std::process::exit(2);
        }
        return;
    }
    if let Some(mode) = args.next_if(|arg| arg == "--events" || arg == "--study") {
        if let Err(error) = events::cli(args.collect(), mode == "--study") {
            eprintln!("{error:#}");
            std::process::exit(2);
        }
        return;
    }
    let research = args.next_if(|arg| arg == "--research").is_some();
    let path = args.next().map(std::path::PathBuf::from);

    gpui_platform::application().run(move |cx| {
        gpui_deck::init(cx);
        ui::preset::register_fonts(cx);
        let tokens = ui::preset::selected().tokens(false);
        cx.bind_keys([
            KeyBinding::new(key!("o"), Open, None),
            KeyBinding::new(key!("shift-o"), OpenFolder, None),
            KeyBinding::new(key!("n"), NewPaper, None),
            KeyBinding::new(key!("s"), Save, None),
            KeyBinding::new(key!("shift-s"), SaveAs, None),
            KeyBinding::new(key!("b"), Compile, None),
            KeyBinding::new(key!("k"), AskAgent, None),
            KeyBinding::new(key!("="), ZoomIn, None),
            KeyBinding::new(key!("-"), ZoomOut, None),
            KeyBinding::new(key!("0"), ZoomToFit, None),
        ]);
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        let opening = if research {
            research_window::open(tokens, path, cx)
        } else {
            open_manuscript(Manuscript::File(path), tokens, cx)
        };
        cx.spawn(async move |cx| match opening.await {
            Ok(_) => cx.update(|cx| cx.activate(true)),
            Err(error) => {
                eprintln!("Paper Factory 창을 열지 못했습니다. {error:#}");
                cx.update(|cx| cx.quit());
            }
        })
        .detach();
    });
}

fn open_manuscript(
    manuscript: Manuscript,
    tokens: ui::preset::Tokens,
    cx: &mut gpui::App,
) -> gpui::Task<anyhow::Result<gpui::WindowHandle<Root>>> {
    cx.open_window(
        WindowOptions {
            titlebar: Some(TitlebarOptions {
                title: Some("Paper Factory".into()),
                ..Default::default()
            }),
            window_bounds: Some(WindowBounds::centered(None, size(px(1440.), px(900.)), cx)),
            ..WindowOptions::default()
        },
        move |window, cx| {
            let workspace = cx.new(|cx| Workspace::new(manuscript, tokens, window, cx));
            cx.new(|cx| Root::new(workspace, window, cx).font_family(tokens.font))
        },
    )
}
