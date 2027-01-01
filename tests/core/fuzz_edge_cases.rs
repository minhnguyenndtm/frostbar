use std::collections::BTreeMap;
use std::fs;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use frostbar::core::apps::AppShortcut;
use frostbar::core::calc::{eval_expr, eval_expr_rich, looks_like_math_expr};
use frostbar::core::config::{Config, PaletteBookmark, PaletteCustomCommand, PaletteSnippet};
use frostbar::core::i18n::Lang;
use frostbar::core::palette::{
    build_entries_full, build_search_url, clipboard_preview, detect_direct_url, expand_alias,
    expand_env_path, frecency_key, fuzzy_score, is_dangerous_palette_action, looks_like_path,
    parse_query, percent_encode_query, PaletteAction, PaletteContext, PaletteFrecency, PaletteMode,
    MAX_PALETTE_ITEMS,
};
use frostbar::core::state::{
    clipboard_file_paths, format_clipboard_files_label, format_clipboard_image_key,
    parse_clipboard_color, AppState, ClipboardEntry, ClipboardImage, ClipboardKind, WmMonitor,
    WmState, WmWindow, WmWorkspace, MAX_CLIPBOARD_BYTES, MAX_CLIPBOARD_CHARS, MAX_CLIPBOARD_IMAGES,
    MAX_CLIPBOARD_IMAGE_BYTES, MAX_CLIPBOARD_IMAGE_DIM, MAX_CLIPBOARD_IMAGE_TOTAL_BYTES,
    MAX_CLIPBOARD_TOTAL,
};
use frostbar::ui::popups::clipboard::{filtered_clipboard_entries, format_bytes_short};

struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed)
    }

    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        let idx = (self.next_u64() as usize) % items.len();
        &items[idx]
    }
}

fn unique_tmp_dir(tag: &str) -> std::path::PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    std::env::temp_dir().join(format!("frostbar_t04_{tag}_{}_{nanos}", std::process::id()))
}

fn rich_wm_state() -> WmState {
    WmState {
        connected: true,
        monitors: vec![WmMonitor {
            id: "m1".into(),
            device_name: "\\\\.\\DISPLAY1".into(),
            has_focus: true,
            workspaces: vec![
                WmWorkspace {
                    name: "1".into(),
                    display_name: Some("Làm việc 🚀".into()),
                    is_displayed: true,
                    has_focus: true,
                    windows: vec![WmWindow {
                        handle: 101,
                        title: "Tiếng Việt — 漢字 — 😀".into(),
                        process_name: "Code.exe".into(),
                        has_focus: true,
                        ..Default::default()
                    }],
                    ..Default::default()
                },
                WmWorkspace {
                    name: "2".into(),
                    ..Default::default()
                },
            ],
            ..Default::default()
        }],
        ..Default::default()
    }
}

#[test]
fn palette_query_fuzzy_url_path_alias_edge_cases_and_fuzz() {
    let inputs = [
        "",
        "   \t\r\n  ",
        ">",
        ">   ",
        "#",
        "!",
        "=",
        "@",
        "$",
        "?",
        "??",
        "?? tiếng việt & a=b+c%20🚀",
        ">🚀",
        "!echo \"a'b\" && whoami",
        "=root(-8, -3)",
        "@ảnh 1920x1080",
        "$độ sáng",
        "\\\\server\\share\\file",
        "\\\\",
        "~",
        "~\\Downloads",
        "~/foo",
        "%",
        "%%",
        "%NO_SUCH_ENV_VAR_XYZ%",
        "%USERPROFILE%",
        "shell:startup",
        "SHELL:AppsFolder",
        "C:\\",
        "c:/Windows/System32",
        "https://",
        "http://example.com/a?b=1&c=2#frag",
        "mailto:test@example.com",
        "localhost",
        "localhost:8080",
        "localhost:notaport",
        ".com",
        "foo.",
        "a.b",
        "a.abcdefghijklm",
        "foo.é",
        "file.exe",
        "notes.md",
        "3.14159",
        "example.com/đường-dẫn",
        "   example.com   ",
        "bad url.com",
    ];

    let mut aliases = BTreeMap::new();
    aliases.insert("g".into(), "? ".into());
    aliases.insert("V".into(), "> volume 50".into());
    aliases.insert("tv".into(), "tiếng việt".into());
    aliases.insert("".into(), "should-not-match".into());

    let apps = [
        AppShortcut {
            name: "Ứng dụng 🚀".into(),
            path: std::path::PathBuf::from("C:\\Apps\\app.lnk"),
        },
        AppShortcut {
            name: String::new(),
            path: std::path::PathBuf::new(),
        },
    ];
    let clipboard = [
        ClipboardEntry {
            text: "a\nb\t  c".repeat(25),
            pinned: true,
            kind: ClipboardKind::Text,
            image: None,
        },
        ClipboardEntry {
            text: "C:\\a\\b.pdf\n\nC:\\c\\tiếng việt.txt\r\n".into(),
            pinned: false,
            kind: ClipboardKind::Files,
            image: None,
        },
        ClipboardEntry {
            text: format_clipboard_image_key(640, 480, 0xDEAD_BEEF),
            pinned: false,
            kind: ClipboardKind::Image,
            image: Some(Arc::new(ClipboardImage {
                width: 640,
                height: 480,
                png: vec![1, 2, 3].into(),
                thumb_w: 1,
                thumb_h: 1,
                thumb_bgra: vec![0, 0, 0, 255].into(),
                hash: 0xDEAD_BEEF,
            })),
        },
        ClipboardEntry {
            text: "img:0x0#0".into(),
            pinned: false,
            kind: ClipboardKind::Image,
            image: None,
        },
    ];
    let snippets = [PaletteSnippet {
        name: "Chữ ký".into(),
        text: "Trân trọng,\nFrostBar 🚀".into(),
    }];
    let bookmarks = [PaletteBookmark {
        name: "Rust Docs".into(),
        url: "https://doc.rust-lang.org".into(),
        keyword: "rs".into(),
    }];
    let custom_commands = [PaletteCustomCommand {
        name: "Lệnh tùy chỉnh".into(),
        command: "cmd /c echo ok".into(),
        subtitle: String::new(),
        admin: false,
    }];
    let wm = rich_wm_state();
    let ctx = PaletteContext {
        apps: &apps,
        clipboard: &clipboard,
        snippets: &snippets,
        bookmarks: &bookmarks,
        custom_commands: &custom_commands,
        aliases: Some(&aliases),
        search_url: "https://example.com/search?q={query}",
        ..Default::default()
    };

    assert_eq!(parse_query(""), (PaletteMode::All, ""));
    assert_eq!(parse_query("  ??  hi  "), (PaletteMode::Web, "hi"));
    assert_eq!(parse_query("?hi"), (PaletteMode::Web, "hi"));
    assert_eq!(parse_query("@  x "), (PaletteMode::Clipboard, "x"));
    assert_eq!(parse_query("=  1+1 "), (PaletteMode::Calc, "1+1"));
    assert_eq!(parse_query("$  wifi "), (PaletteMode::Settings, "wifi"));
    assert_eq!(expand_alias("", &aliases).as_ref(), "");
    assert_eq!(expand_alias("   ", &aliases).as_ref(), "   ");
    assert_eq!(expand_alias("g rust", &aliases).as_ref(), "? rust");
    assert_eq!(expand_alias("v", &aliases).as_ref(), "> volume 50");
    assert_eq!(
        expand_alias("TV extra", &aliases).as_ref(),
        "tiếng việt extra"
    );

    assert_eq!(build_search_url("", "rust"), None);
    assert_eq!(build_search_url("https://s?q={query}", "   "), None);
    assert_eq!(
        build_search_url("https://s?q=", "a+b&c 🚀").as_deref(),
        Some("https://s?q=a%2Bb%26c%20%F0%9F%9A%80")
    );
    assert_eq!(percent_encode_query(""), "");
    assert_eq!(percent_encode_query("A-z_0.9~"), "A-z_0.9~");
    assert_eq!(detect_direct_url(""), None);
    assert_eq!(detect_direct_url("foo.é"), None);
    assert_eq!(detect_direct_url("a.abcdefghijklm"), None);
    assert_eq!(detect_direct_url("file.json"), None);
    assert_eq!(
        detect_direct_url("localhost:3000").as_deref(),
        Some("http://localhost:3000")
    );
    assert_eq!(expand_env_path(""), "");
    assert_eq!(expand_env_path("%UNCLOSED"), "%UNCLOSED");
    assert_eq!(expand_env_path("%%"), "%%");
    assert!(looks_like_path("\\\\host\\share"));
    assert!(looks_like_path("~"));
    assert!(looks_like_path("%USERPROFILE%"));
    assert!(!looks_like_path("%NO_CLOSE"));
    assert!(!looks_like_path("C:"));

    // Multi-byte truncation must preserve valid UTF-8 and cap at 80 chars.
    let long_emoji = "😀é".repeat(120);
    let prev = clipboard_preview(&long_emoji);
    assert_eq!(prev.chars().count(), 80);
    assert!(prev.ends_with('…'));
    assert_eq!(clipboard_preview("   \n\t  "), "");

    // Verify all inputs across both EN and VI without panics and within item cap.
    for input in inputs {
        let _ = expand_alias(input, &aliases);
        let _ = detect_direct_url(input);
        let _ = expand_env_path(input);
        let _ = looks_like_path(input);
        let _ = fuzzy_score(input, "Tiếng Việt — 漢字 — 😀");
        for lang in [Lang::En, Lang::Vi] {
            let entries = build_entries_full(input, &wm, lang, &ctx);
            assert!(entries.len() <= MAX_PALETTE_ITEMS);
            for e in entries {
                let _ = frecency_key(&e.action);
                let _ = is_dangerous_palette_action(&e.action);
            }
        }
    }

    assert!(fuzzy_score("😀", "a😀b").is_some());
    assert_eq!(fuzzy_score("a", ""), None);
    assert_eq!(fuzzy_score("", ""), Some((0, Vec::new())));

    let mut rng = Rng::new(0x00C0_FFEE_5EED_0001);
    let tokens = [
        ">",
        "#",
        "!",
        "=",
        "@",
        "$",
        "?",
        "??",
        " ",
        "\t",
        "a",
        "Z",
        "0",
        "9",
        ".",
        "/",
        "\\",
        "%",
        "~",
        "é",
        "đ",
        "漢",
        "😀",
        "e\u{0301}",
        "\u{200d}",
        ":",
        "-",
        "_",
        "+",
        "^",
        "(",
        ")",
    ];
    let mut s = String::new();
    for _ in 0..400 {
        s.clear();
        let len = (rng.next_u64() as usize) % 24;
        for _ in 0..len {
            s.push_str(rng.pick(&tokens));
        }
        let lang = if (rng.next_u64() & 1) == 0 {
            Lang::En
        } else {
            Lang::Vi
        };
        let entries = build_entries_full(&s, &wm, lang, &ctx);
        assert!(entries.len() <= MAX_PALETTE_ITEMS);
        let _ = detect_direct_url(&s);
        let _ = expand_env_path(&s);
        let _ = percent_encode_query(&s);
    }

    // Frecency edge cases: empty key, Unicode key, u64::MAX timestamp, corrupt JSON.
    let mut frec = PaletteFrecency::default();
    frec.record_use("", u64::MAX);
    assert!(frec.entries.is_empty());
    frec.record_use("app:tiếng_việt_🚀", 0);
    assert!(frec.bonus("app:tiếng_việt_🚀", u64::MAX) >= 1);
    // src/core/palette/frecency.rs caps entries at MAX_FRECENCY_ENTRIES (200).
    for i in 0..210 {
        frec.record_use(&format!("k:{i}"), u64::MAX.saturating_sub(i as u64));
    }
    assert!(frec.entries.len() <= 200);
    assert!(is_dangerous_palette_action(&PaletteAction::EmptyRecycleBin));
    assert!(!is_dangerous_palette_action(&PaletteAction::OpenConfig));

    let dir = unique_tmp_dir("frecency_corrupt");
    fs::create_dir_all(&dir).expect("mkdir");
    let bad = dir.join("palette_frecency.json");
    fs::write(&bad, b"{invalid utf8 \xff\xfe").expect("write");
    assert_eq!(PaletteFrecency::load_from(&bad), PaletteFrecency::default());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn clipboard_parsers_filters_and_ring_buffer_boundaries() {
    // Color parser boundaries & Unicode/length rejection.
    assert_eq!(parse_clipboard_color(""), None);
    assert_eq!(parse_clipboard_color("   "), None);
    assert_eq!(parse_clipboard_color("#"), None);
    assert_eq!(parse_clipboard_color("#12"), None);
    assert_eq!(parse_clipboard_color("#1234"), None);
    assert_eq!(parse_clipboard_color("#12345"), None);
    assert_eq!(parse_clipboard_color("#1234567"), None);
    assert_eq!(parse_clipboard_color("#123456789"), None);
    assert_eq!(parse_clipboard_color("#ééé"), None);
    assert_eq!(parse_clipboard_color("#f0a"), Some((255, 0, 170)));
    assert_eq!(parse_clipboard_color("#0A1b2C"), Some((10, 27, 44)));
    assert_eq!(parse_clipboard_color("#0A1b2Cff"), Some((10, 27, 44)));
    assert_eq!(parse_clipboard_color("#0A1b2Czz"), None);
    assert_eq!(
        parse_clipboard_color("rgb(0, 128, 255)"),
        Some((0, 128, 255))
    );
    assert_eq!(parse_clipboard_color("rgb(256, 0, 0)"), None);
    assert_eq!(parse_clipboard_color("rgb(-1, 0, 0)"), None);
    assert_eq!(parse_clipboard_color("rgb(1, 2)"), None);
    assert_eq!(parse_clipboard_color("rgb(1, 2, 3, 4)"), None);
    assert_eq!(parse_clipboard_color("rgba(1, 2, 3, 0.5)"), Some((1, 2, 3)));
    assert_eq!(parse_clipboard_color("rgba(1, 2, 3, 50%)"), Some((1, 2, 3)));
    assert_eq!(parse_clipboard_color("rgba(1, 2, 3, -0.1)"), None);
    assert_eq!(parse_clipboard_color("rgba(1, 2, 3, NaN)"), None);
    assert_eq!(parse_clipboard_color("rgba(1, 2, 3, inf)"), None);
    assert_eq!(parse_clipboard_color("RGBA(1,2,3,1)"), Some((1, 2, 3)));
    assert_eq!(
        parse_clipboard_color(&format!("rgb(0,0,0){}", " ".repeat(40))),
        Some((0, 0, 0))
    );
    assert_eq!(parse_clipboard_color(&"x".repeat(41)), None);

    // File path list & label formatting.
    assert!(clipboard_file_paths("").is_empty());
    assert!(clipboard_file_paths("\n  \r\n\t ").is_empty());
    assert_eq!(format_clipboard_files_label(""), "");
    assert_eq!(format_clipboard_files_label("C:\\dir\\"), "dir");
    assert_eq!(format_clipboard_files_label("///"), "///");
    assert_eq!(
        format_clipboard_files_label("C:\\a\\báo cáo.pdf\n\nD:\\x\\y.txt"),
        "báo cáo.pdf (+1)"
    );

    assert_eq!(format_bytes_short(0), "0 B");
    assert_eq!(format_bytes_short(1023), "1023 B");
    assert_eq!(format_bytes_short(1024), "1.0 KB");
    assert_eq!(format_bytes_short(1024 * 1024), "1.0 MB");

    // Ring buffer boundaries: empty, oversize bytes, oversize multi-byte chars, pin retention, image caps.
    let state = AppState::new(Config::default());
    assert!(!state.push_clipboard_entry_kind("   \n\t ".into(), ClipboardKind::Text, 5));
    assert!(!state.push_clipboard_entry_kind(
        "a".repeat(MAX_CLIPBOARD_BYTES + 1),
        ClipboardKind::Text,
        5
    ));
    // 4097 2-byte chars = 8194 bytes (> MAX_CLIPBOARD_BYTES & MAX_CLIPBOARD_CHARS), test exact char cap too.
    assert!(!state.push_clipboard_entry_kind(
        "a".repeat(MAX_CLIPBOARD_CHARS + 1),
        ClipboardKind::Text,
        5
    ));
    assert!(state.push_clipboard_entry_kind(
        "a".repeat(MAX_CLIPBOARD_CHARS),
        ClipboardKind::Text,
        5
    ));
    assert!(state.push_clipboard_entry_kind(
        "é".repeat(MAX_CLIPBOARD_CHARS),
        ClipboardKind::Text,
        5
    ));
    assert!(!state.push_clipboard_entry_kind("😀".repeat(2049), ClipboardKind::Text, 5));

    // Pinned entries survive eviction and re-insertion preserves pin.
    assert!(state.push_clipboard_entry_kind("pin-me".into(), ClipboardKind::Text, 5));
    assert!(state.toggle_clipboard_pin("pin-me"));
    for i in 0..10 {
        assert!(state.push_clipboard_entry_kind(format!("item-{i}"), ClipboardKind::Text, 5));
    }
    assert!(state.push_clipboard_entry_kind("pin-me".into(), ClipboardKind::Text, 5));
    let snap = state.clipboard_entries_snapshot();
    assert!(snap.iter().any(|e| e.text == "pin-me" && e.pinned));
    assert_eq!(snap.iter().filter(|e| !e.pinned).count(), 5);
    assert!(snap.len() <= MAX_CLIPBOARD_TOTAL);

    // Pinned entry survives eviction even at MAX_CLIPBOARD_TOTAL cap.
    let full_state = AppState::new(Config::default());
    assert!(full_state.push_clipboard_entry_kind("old-pin".into(), ClipboardKind::Text, 50));
    assert!(full_state.toggle_clipboard_pin("old-pin"));
    for i in 0..55 {
        assert!(full_state.push_clipboard_entry_kind(format!("fill-{i}"), ClipboardKind::Text, 50));
    }
    let full_snap = full_state.clipboard_entries_snapshot();
    assert_eq!(full_snap.len(), MAX_CLIPBOARD_TOTAL);
    assert!(full_snap.iter().any(|e| e.text == "old-pin" && e.pinned));

    // Image validation boundaries.
    let make_img = |w, h, len, hash| {
        Arc::new(ClipboardImage {
            width: w,
            height: h,
            png: vec![0x89; len].into(),
            thumb_w: 1,
            thumb_h: 1,
            thumb_bgra: vec![0, 0, 0, 255].into(),
            hash,
        })
    };
    assert!(!state.push_clipboard_image(make_img(0, 10, 8, 1), 10));
    assert!(!state.push_clipboard_image(make_img(10, 0, 8, 2), 10));
    assert!(!state.push_clipboard_image(make_img(MAX_CLIPBOARD_IMAGE_DIM + 1, 10, 8, 3), 10));
    assert!(!state.push_clipboard_image(make_img(10, 10, 0, 4), 10));
    assert!(!state.push_clipboard_image(make_img(10, 10, MAX_CLIPBOARD_IMAGE_BYTES + 1, 5), 10));

    let img_state = AppState::new(Config::default());
    for i in 0..(MAX_CLIPBOARD_IMAGES + 3) {
        assert!(img_state.push_clipboard_image(make_img(100, 50, 16, i as u64), 20));
    }
    assert_eq!(
        img_state.clipboard_entries_snapshot().len(),
        MAX_CLIPBOARD_IMAGES
    );

    // Total bytes cap always keeps the newest unpinned image even when exceeding total cap.
    let cap_state = AppState::new(Config::default());
    let big_len = (MAX_CLIPBOARD_IMAGE_TOTAL_BYTES / 3) + 1;
    for i in 0..4u64 {
        assert!(cap_state.push_clipboard_image(make_img(10, 10, big_len, i), 20));
    }
    let kept = cap_state.clipboard_entries_snapshot();
    assert_eq!(kept.len(), 2);
    assert_eq!(kept[0].text, format_clipboard_image_key(10, 10, 3));

    // Filter handles image keywords EN/VI and dimensions.
    let all = img_state.clipboard_entries_snapshot();
    assert_eq!(filtered_clipboard_entries(&all, "").len(), all.len());
    assert_eq!(filtered_clipboard_entries(&all, "ảnh").len(), all.len());
    assert_eq!(filtered_clipboard_entries(&all, "image").len(), all.len());
    assert_eq!(filtered_clipboard_entries(&all, "100x50").len(), all.len());
    assert!(filtered_clipboard_entries(&all, "999x999").is_empty());
}

#[test]
fn calc_extreme_numbers_unicode_depth_and_fuzz() {
    let cases = [
        ("", None),
        ("   \t\r\n ", None),
        ("×", None),
        ("2×3", None),
        ("2÷1", None),
        ("−5", None),
        ("2²", None),
        ("tiếng việt", None),
        ("😀+1", None),
        ("-0", Some("0")),
        ("0 * -1", Some("0")),
        ("1 / 0", None),
        ("1 % 0", None),
        ("0 % 0", None),
        ("999^999", None),
        ("0^0", Some("1")),
        ("(-2)^3", Some("-8")),
        ("(-2)^0.5", None),
        ("pow(-1, 0.5)", None),
        ("sqrt(-1)", None),
        ("sqrt(0)", Some("0")),
        ("log(0)", None),
        ("log(-10)", None),
        ("ln(0)", None),
        ("ln(-1)", None),
        ("logn(10, 1)", None),
        ("logn(10, 0)", None),
        ("logn(-10, 2)", None),
        ("root(-8, 3)", Some("-2")),
        ("root(-8, -3)", Some("-0.5")),
        ("root(-8, 0)", None),
        ("root(-8, -9223372036854775808)", None),
        ("root(-8, 2)", None),
        ("0x", None),
        ("0b", None),
        ("0o", None),
        ("0xGGGG", None),
        ("0b102", None),
        ("0o8", None),
        ("0xFFFFFFFFFFFFFFFF", Some("18446744073709551616")),
        ("0xFFFFFFFFFFFFFFFFF", None),
        ("0x1_00 + 0b1_0 + 0o1_0", Some("266")),
        (
            "999999999999999999999999999999",
            Some("1000000000000000019884624838656"), // IEEE-754 f64 rounding
        ),
        ("1e5", None),
        (".", None),
        ("..", None),
        ("1.2.3", None),
        ("sqrt()", None),
        ("sqrt(1, 2)", None),
        ("pow(2)", None),
        ("pow(2, 3, 4)", None),
        ("unknown(1)", None),
        ("pi", Some("3.141593")),
        ("e", Some("2.718282")),
        ("1 + )", None),
        ("(1 + 2", None),
        ("1 2", None),
        ("()", None),
        ("abs(-42)", Some("42")),
        ("round(2.5)", Some("3")),
        ("floor(-1.2)", Some("-2")),
        ("ceil(-1.2)", Some("-1")),
        ("sin(0) + cos(0) + tan(0)", Some("1")),
    ];

    for (expr, expected) in cases {
        assert_eq!(eval_expr(expr).as_deref(), expected, "expr={expr:?}");
        assert_eq!(eval_expr_rich(expr).map(|r| r.value).as_deref(), expected);
        let _ = looks_like_math_expr(expr);
    }

    // Check alt hex/bin boundaries.
    assert_eq!(
        eval_expr_rich("65535").and_then(|r| r.alt).as_deref(),
        Some("hex: 0xFFFF · bin: 0b1111111111111111")
    );
    assert_eq!(
        eval_expr_rich("65536").and_then(|r| r.alt).as_deref(),
        Some("hex: 0x10000")
    );
    assert_eq!(eval_expr_rich("1000000000001").and_then(|r| r.alt), None);
    assert_eq!(eval_expr_rich("-1").and_then(|r| r.alt), None);

    // Recursion depth guards across parens, unary chains, and nested functions.
    assert_eq!(
        eval_expr(&format!("{}1{}", "(".repeat(200), ")".repeat(200))),
        None
    );
    assert_eq!(eval_expr(&format!("{}1", "-".repeat(200))), None);
    assert_eq!(
        eval_expr(&format!("{}1{}", "sqrt(".repeat(200), ")".repeat(200))),
        None
    );
    assert_eq!(
        eval_expr(&format!("pow({})", vec!["1"; 500].join(","))),
        None
    );

    // Deterministic token fuzz: never panic, and any accepted output must parse as finite f64.
    let mut rng = Rng::new(0xCA1C_F022_0002);
    let toks = [
        "0",
        "1",
        "9",
        ".",
        "_",
        "x",
        "b",
        "o",
        "+",
        "-",
        "*",
        "/",
        "%",
        "^",
        "(",
        ")",
        ",",
        " ",
        "pi",
        "e",
        "sqrt(",
        "root(",
        "pow(",
        "log(",
        "ln(",
        "logn(",
        "abs(",
        "sin(",
        "é",
        "😀",
        "99999999999",
        "0xF",
    ];
    let mut expr = String::new();
    for _ in 0..800 {
        expr.clear();
        let n = (rng.next_u64() as usize) % 20;
        for _ in 0..n {
            expr.push_str(rng.pick(&toks));
        }
        if let Some(res) = eval_expr_rich(&expr) {
            let parsed: f64 = res.value.parse().unwrap_or_else(|e| {
                panic!("non-numeric output {:?} for {:?}: {e}", res.value, expr)
            });
            assert!(
                parsed.is_finite(),
                "non-finite output for {expr:?}: {res:?}"
            );
            assert_ne!(res.value, "-0", "negative zero leaked for {expr:?}");
        }
    }
}
