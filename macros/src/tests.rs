//! Unit tests of the macros on token streams.

use proc_macro2::TokenStream;
use quote::quote;

use crate::{commands, main_function};

/// Expands `#[commands("cats")]` on an `impl` block with these items.
fn block(items: TokenStream) -> String {
    commands::expand(quote!("cats"), quote!(impl Cats { #items })).to_string()
}

/// Returns the attribute and the block that the commands are expected to become.
fn controller(items: TokenStream) -> String {
    quote!(#[::pravel::controller("")] impl Cats { #items }).to_string()
}

/// Checks that `output` has these errors and no other.
fn assert_errors(output: &str, messages: &[&str]) {
    assert_eq!(
        output.matches("compile_error").count(),
        messages.len(),
        "{output}"
    );
    for message in messages {
        // The message is in a string literal of the output.
        let written = format!("{message:?}");
        assert!(
            output.contains(written.trim_matches('"')),
            "{message}\n{output}"
        );
    }
}

/// Every row of section 5.1 of the spec: the name, a field, the whole payload, a renamed field, pipes and the window.
#[test]
fn attributes_become_builders() {
    let output = block(quote! {
        fn constructor(cats: CatsService);
        #[command("find")]
        #[use_guards(Auth)]
        async fn find(id: u64, #[context] ctx: ExecutionContext) {}
        #[pravel_app::command("create.one")]
        async fn create(#[payload] dto: Dto, #[payload("ownerId")] owner_id: u64) {}
        #[command("rename")]
        async fn rename(#[payload("id", ParseIntPipe, Even)] id: i64, window: pravel_app::CallerWindow) {}
    });
    let expected = controller(quote! {
        fn constructor(cats: CatsService);
        #[route(::pravel_app::command("cats.find"))]
        #[use_guards(Auth)]
        async fn find(
            #[custom({
                let __pravel_source = ::pravel_app::command_field("id").to::<u64>();
                (&::pravel::__private::ValidateProbe::of(&__pravel_source)).__pravel_validated(__pravel_source)
            })] id: u64,
            #[context] ctx: ExecutionContext
        ) {}
        #[route(::pravel_app::command("cats.create.one"))]
        async fn create(
            #[custom({
                let __pravel_source = ::pravel_app::command_payload().to::<Dto>();
                (&::pravel::__private::ValidateProbe::of(&__pravel_source)).__pravel_validated(__pravel_source)
            })] dto: Dto,
            #[custom({
                let __pravel_source = ::pravel_app::command_field("ownerId").to::<u64>();
                (&::pravel::__private::ValidateProbe::of(&__pravel_source)).__pravel_validated(__pravel_source)
            })] owner_id: u64
        ) {}
        #[route(::pravel_app::command("cats.rename"))]
        async fn rename(
            #[custom(::pravel_app::command_field("id").pipe(ParseIntPipe).pipe(Even))] id: i64,
            #[custom(::pravel_app::caller_window())] window: pravel_app::CallerWindow
        ) {}
    });
    assert_eq!(output, expected);
}

/// AP-R2, AP-R5: without a prefix the name is the one of the command, and a field is named as written.
#[test]
fn names() {
    for arguments in [quote!(), quote!("a.b")] {
        let prefix = if arguments.is_empty() { "" } else { "a.b." };
        let item = quote!(impl Cats {
            #[command("x")]
            fn x(r#type: u64, _id: u64, mut ownerId: u64) {}
        });
        let output = commands::expand(arguments, item).to_string();
        for name in [
            format!("command (\"{prefix}x\")"),
            "command_field (\"type\")".to_owned(),
            "command_field (\"_id\")".to_owned(),
            "command_field (\"ownerId\")".to_owned(),
        ] {
            assert!(output.contains(&name), "{name}\n{output}");
        }
        assert_errors(&output, &[]);
    }
}

/// What `#[controller]` understands is left to it, and so is code without attributes of pravel.
#[test]
fn the_rest_is_unchanged() {
    let items = quote! {
        const LIMIT: usize = 1;
        fn new(cats: Arc<CatsService>) -> Self { Self { cats } }
        fn helper(&self, n: i64) -> i64 { n }
        #[cfg(unix)]
        #[route(custom_trigger())]
        fn built(&self, #[request_scoped] db: Arc<Db>, #[custom(x())] x: X, #[auth::claim("sub")] sub: String) {}
    };
    assert_eq!(block(items.clone()), controller(items));
}

/// A method with a mistake loses its attributes, so that `#[controller]` does not report it again.
#[test]
fn a_mistake_is_reported_once() {
    let output = block(quote! {
        #[doc = "Kept."]
        #[use_guards(Auth)]
        #[command]
        fn wrong(&self, #[payload] dto: Dto) {}
    });
    let kept = controller(quote!(
        #[doc = "Kept."]
        fn wrong(&self, dto: Dto) {}
    ));
    assert!(output.starts_with(&kept), "{output}");
    assert_errors(&output, &["a command needs a name: `#[command(\"find\")]`"]);
}

/// AP-R4: names are case-sensitive, and methods under `#[cfg]` may share one.
#[test]
fn names_that_are_not_duplicates() {
    let output = block(quote! {
        #[command("open")]
        fn a() {}
        #[command("Open")]
        fn b() {}
        #[cfg(unix)]
        #[command("path")]
        fn c() {}
        #[cfg(windows)]
        #[command("path")]
        fn d() {}
    });
    assert_errors(&output, &[]);
}

/// Mistakes in a block that have no number in the spec.
#[test]
fn mistakes_in_a_block() {
    let cases = [
        (
            quote!(
                #[command("a", "b")]
                fn f() {}
            ),
            "only the name goes here. Remove this argument",
        ),
        (
            quote!(
                #[command("a")]
                #[command("b")]
                fn f() {}
            ),
            "a method is one command. Remove this attribute, or add another method",
        ),
        (
            quote!(
                #[command("a")]
                fn new() {}
            ),
            "`new` is the constructor and cannot be a command",
        ),
        (
            quote!(
                #[command("a")]
                async fn on_module_init() -> Result<()> {}
            ),
            "`on_module_init` is a lifecycle hook, which pravel calls itself. Remove `#[command]`, or rename the method",
        ),
        (
            quote!(
                #[command("a")]
                fn f(#[payload(ownerId)] id: u64) {}
            ),
            "the name goes in quotes: `#[payload(\"ownerId\")]`",
        ),
        (
            quote!(
                #[command("a")]
                fn f(#[payload = "id"] id: u64) {}
            ),
            "write the name of the field in parentheses",
        ),
        (
            quote!(
                #[command("a")]
                fn f((a, b): (u64, u64)) {}
            ),
            "this parameter has no name",
        ),
        (
            quote!(
                #[command("a")]
                fn f(
                    #[payload]
                    #[context]
                    a: u64,
                ) {
                }
            ),
            "a parameter has one source",
        ),
        (
            quote!(
                #[command("a")]
                fn f(#[use_pipes(P)] a: u64) {}
            ),
            "`#[use_pipes]` belongs on the method. For a pipe on one parameter",
        ),
        (
            quote!(
                #[command("a")]
                #[http_code(StatusCode::OK)]
                fn f() {}
            ),
            "a command has no `#[http_code]`, which is for HTTP routes",
        ),
        (
            quote!(
                #[command("a")]
                fn f(#[cfg_attr(unix, payload)] a: u64) {}
            ),
            "`#[payload]` is not supported inside `#[cfg_attr]`",
        ),
        (
            quote!(
                #[use_guards(Auth)]
                fn f() {}
            ),
            "`f` is not a command. Add `#[command(\"f\")]`",
        ),
        (
            quote!(
                #[command("a")]
                fn f(a: A, b: A, c: A, d: A, e: A, f: A, g: A, h: A, i: A, j: A) {}
            ),
            "a command takes at most 8 parameters. Group `i` and others",
        ),
    ];
    for (items, message) in cases {
        assert_errors(&block(items), &[message]);
    }
}

/// Mistakes around the block that have no number in the spec.
#[test]
fn mistakes_on_the_block() {
    let cases = [
        (
            quote!(
                struct Cats;
            ),
            "`#[commands]` goes on the `impl X` block that contains the commands",
        ),
        (
            quote!(impl Controller for Cats {}),
            "`#[commands]` goes on the `impl X` block that contains the commands",
        ),
        (
            quote!(
                #[controller("cats")]
                impl Cats {}
            ),
            "`#[commands]` already makes the class a controller",
        ),
        (
            quote!(
                #[command("cats")]
                impl Cats {}
            ),
            "`#[command]` belongs on a method, not on the block",
        ),
    ];
    for (item, message) in cases {
        let output = commands::expand(quote!(), item).to_string();
        assert_errors(&output, &[message]);
    }
}

/// Section 5.2 of the spec: every option becomes the builder call of the same name, and the body runs first.
#[test]
fn main_becomes_builder_calls() {
    let arguments = quote! {
        module = cats::AppModule<Real>,
        title = "Cats",
        desktop(width = 1024, height = 768.5, resizable = false),
        configure = |app| { app.use_global_guards(Auth); },
        tauri = plugins,
        listen = "127.0.0.1:3000",
        error_dialog = false,
    };
    let item = quote! {
        #[allow(unused)]
        fn main() { println!("first"); }
    };
    let expected = quote! {
        #[allow(unused)]
        fn main() -> ::std::process::ExitCode {
            #[doc = r" Runs what stands in `main`, before anything of the framework."]
            fn __pravel_main() { println!("first"); }
            __pravel_main();
            ::pravel_app::DesktopApp::<cats::AppModule<Real> >::new(::tauri::generate_context!())
                .title("Cats")
                .width(1024.0)
                .height(768.5)
                .resizable(false)
                .configure(|app| { app.use_global_guards(Auth); })
                .tauri(plugins)
                .listen(::std::net::SocketAddr::from(([127u8, 0u8, 0u8, 1u8], 3000u16)))
                .error_dialog(false)
                .run()
        }
    };
    let output = main_function::expand(arguments, item).to_string();
    assert_eq!(output, expected.to_string());
}

/// Only `module` is required, and an address may be of IPv6.
#[test]
fn main_with_few_options() {
    let item = quote!(
        fn main() {}
    );
    let output = main_function::expand(quote!(module = AppModule), item.clone()).to_string();
    let last =
        quote!(::pravel_app::DesktopApp::<AppModule>::new(::tauri::generate_context!()).run());
    assert!(output.contains(&last.to_string()), "{output}");
    let output = main_function::expand(quote!(module = A, listen = "[::1]:80"), item).to_string();
    let address = quote!(::std::net::Ipv6Addr::from([
        0u16, 0u16, 0u16, 0u16, 0u16, 0u16, 0u16, 1u16
    ]));
    assert!(output.contains(&address.to_string()), "{output}");
}

/// Mistakes in the options that have no number in the spec, and values that are not what an option takes.
#[test]
fn mistakes_in_the_options() {
    let size = "the width must be a positive number";
    let address = "expected an address with a port";
    let cases = [
        (quote!(module), "write `module = AppModule`"),
        (
            quote!(module = A, title = 1),
            "the title must be a string literal",
        ),
        (
            quote!(module = A, title),
            "the title must be a string literal",
        ),
        (
            quote!(module = A, desktop),
            "write `desktop(width = 1024, height = 768)`",
        ),
        (
            quote!(module = A, tauri),
            "`tauri` needs a function or a closure",
        ),
        (quote!(module = A, desktop(width = 0)), size),
        (quote!(module = A, desktop(width = -1.5)), size),
        (quote!(module = A, desktop(width = "wide")), size),
        (quote!(module = A, desktop(width = 1e999)), size),
        (
            quote!(module = A, desktop(resizable = 1)),
            "`resizable` must be `true` or `false`",
        ),
        (
            quote!(module = A, desktop(depth = 1)),
            "unknown option `depth`: expected `width`, `height` or `resizable`",
        ),
        (
            quote!(module = A, desktop(width = 1, width = 2)),
            "the option `width` is given twice",
        ),
        (quote!(module = A, listen = 3000), address),
        (
            quote!(module = A, error_dialog),
            "`error_dialog` must be `true` or `false`",
        ),
        (quote!(module = A, listen = "localhost:3000"), address),
        (quote!(module = A, listen = "127.0.0.1"), address),
        (
            quote!(module = A, resizable),
            "write it in the group of its target: `desktop(resizable = false)`",
        ),
        (quote!(module = A title = "x"), "expected `,`"),
    ];
    for (arguments, message) in cases {
        let output = main_function::expand(
            arguments,
            quote!(
                fn main() {}
            ),
        )
        .to_string();
        assert_errors(&output, &[message]);
    }
}

/// A wrong `main` leaves a right one behind, so that rustc reports nothing else for it.
#[test]
fn a_wrong_main_is_reported_once() {
    let message =
        "`#[pravel_app::main]` belongs on `fn main()` without parameters, `async` or a return type";
    for item in [
        quote!(
            async fn main() {
                run().await
            }
        ),
        quote!(
            fn main(count: u8) -> u8 {
                count
            }
        ),
        quote!(
            fn main<T>() {}
        ),
        quote!(
            fn main() -> ExitCode {
                run()
            }
        ),
    ] {
        let output = main_function::expand(quote!(module = A), item).to_string();
        assert!(output.starts_with("fn main () { }"), "{output}");
        assert_errors(&output, &[message]);
    }
    for item in [
        quote!(
            fn start() {}
        ),
        quote!(
            struct Main;
        ),
    ] {
        let output = main_function::expand(quote!(module = A), item.clone()).to_string();
        assert!(output.starts_with(&item.to_string()), "{output}");
        assert_errors(&output, &[message]);
    }
}
