//! `#[commands]` and the same commands written by hand give the same answers for the same calls.

use pravel::prelude::*;
use pravel_app::{RunningApp, WindowEmitter};
use pravel_testing::Test;
use serde::Deserialize;
use serde_json::{Value, json};

/// A DTO with a rule.
#[derive(Deserialize)]
pub struct CreateCat {
    name: String,
}

impl Validate for CreateCat {
    /// Refuses an empty name.
    fn validate(&self) -> Vec<String> {
        match self.name.is_empty() {
            true => vec!["name must not be empty".to_owned()],
            false => Vec::new(),
        }
    }
}

/// Refuses every call.
#[injectable]
pub struct Deny;

impl CanActivate for Deny {
    /// Refuses.
    async fn can_activate(&self, _ctx: &ExecutionContext) -> Result<bool> {
        Ok(false)
    }
}

/// Finds the first cat only.
fn find(id: u64) -> Result<String> {
    if id == 1 {
        Ok("Tom".into())
    } else {
        Err(NotFoundException::new("no such cat").into())
    }
}

/// The commands in the syntax of the macros.
mod sugar {
    use super::*;
    use pravel_app::{CallerWindow, WindowModule, command_bytes, commands};

    /// The root module.
    #[module(imports = [WindowModule], controllers = [Cats, Plain], providers = [Deny])]
    pub struct App;

    #[commands("cats")]
    impl Cats {
        fn constructor(window: WindowEmitter);

        /// Reads a field.
        #[command("find")]
        async fn find(id: u64) -> Result<String> {
            super::find(id)
        }

        /// Reads an optional field.
        #[command("maybe")]
        async fn maybe(id: Option<u64>) -> Option<u64> {
            id
        }

        /// Reads the whole payload and tells every window.
        #[command("create")]
        async fn create(#[payload] dto: CreateCat) -> Result<String> {
            self.window.emit("cats:created", &dto.name)?;
            Ok(dto.name)
        }

        /// Reads a field that is validated.
        #[command("nested")]
        async fn nested(cat: CreateCat) -> String {
            cat.name
        }

        /// Reads fields under other names, one through a pipe.
        #[command("owner.set")]
        async fn set_owner(
            #[payload("ownerId")] owner: u64,
            #[payload("catId", ParseIntPipe)] cat: i64,
        ) -> (u64, i64) {
            (owner, cat)
        }

        /// Reads the whole payload through a pipe.
        #[command("number")]
        async fn number(#[payload(ParseIntPipe)] number: i64) -> i64 {
            number
        }

        /// Reads bytes.
        #[command("photo")]
        async fn photo(#[custom(command_bytes())] data: Vec<u8>) -> usize {
            data.len()
        }

        /// Reads the window and the context.
        #[command("who")]
        async fn who(window: CallerWindow, #[context] ctx: ExecutionContext) -> String {
            format!("{} {}", window.label(), ctx.get_handler().name())
        }

        /// Never runs.
        #[command("deny")]
        #[use_guards(Deny)]
        async fn deny() {}
    }

    /// Commands without a prefix.
    #[commands]
    impl Plain {
        /// Returns nothing.
        #[command("ping")]
        async fn ping() {}
    }
}

/// The commands without macros of this crate.
mod by_hand {
    use super::*;
    use pravel::{ValidationPipe, context};
    use pravel_app::{
        CallerWindow, WindowModule, caller_window, command, command_bytes, command_field,
        command_payload,
    };

    /// The root module.
    #[module(imports = [WindowModule], controllers = [Cats, Plain], providers = [Deny, Cats, Plain])]
    pub struct App;

    /// The class with the prefix.
    pub struct Cats {
        window: Arc<WindowEmitter>,
    }

    impl Injectable for Cats {
        type Dependencies = (Arc<WindowEmitter>,);

        /// Takes the emitter. Never fails.
        async fn inject((window,): Self::Dependencies) -> Result<Self> {
            Ok(Self { window })
        }
    }

    impl Controller for Cats {
        type Injectables = ();

        /// Declares the commands.
        fn routes((): ()) -> ControllerBuilder<Self> {
            ControllerBuilder::new("")
                .route(
                    command("cats.find")
                        .params((command_field("id").to::<u64>(),))
                        .handler(Self::find),
                )
                .route(
                    command("cats.maybe")
                        .params((command_field("id").to::<Option<u64>>(),))
                        .handler(Self::maybe),
                )
                .route(
                    command("cats.create")
                        .params((command_payload().pipe(ValidationPipe::<CreateCat>::new()),))
                        .handler(Self::create),
                )
                .route(
                    command("cats.nested")
                        .params((command_field("cat").pipe(ValidationPipe::<CreateCat>::new()),))
                        .handler(Self::nested),
                )
                .route(
                    command("cats.owner.set")
                        .params((
                            command_field("ownerId").to::<u64>(),
                            command_field("catId").pipe(ParseIntPipe),
                        ))
                        .handler(Self::set_owner),
                )
                .route(
                    command("cats.number")
                        .params((command_payload().pipe(ParseIntPipe),))
                        .handler(Self::number),
                )
                .route(
                    command("cats.photo")
                        .params((command_bytes(),))
                        .handler(Self::photo),
                )
                .route(
                    command("cats.who")
                        .params((caller_window(), context()))
                        .handler(Self::who),
                )
                .route(command("cats.deny").use_guards(Deny).handler(Self::deny))
        }
    }

    impl Cats {
        /// Reads a field.
        async fn find(self: Arc<Self>, id: u64) -> Result<String> {
            super::find(id)
        }

        /// Reads an optional field.
        async fn maybe(self: Arc<Self>, id: Option<u64>) -> Result<Option<u64>> {
            Ok(id)
        }

        /// Reads the whole payload and tells every window.
        async fn create(self: Arc<Self>, dto: CreateCat) -> Result<String> {
            self.window.emit("cats:created", &dto.name)?;
            Ok(dto.name)
        }

        /// Reads a field that is validated.
        async fn nested(self: Arc<Self>, cat: CreateCat) -> Result<String> {
            Ok(cat.name)
        }

        /// Reads fields under other names, one through a pipe.
        async fn set_owner(self: Arc<Self>, owner: u64, cat: i64) -> Result<(u64, i64)> {
            Ok((owner, cat))
        }

        /// Reads the whole payload through a pipe.
        async fn number(self: Arc<Self>, number: i64) -> Result<i64> {
            Ok(number)
        }

        /// Reads bytes.
        async fn photo(self: Arc<Self>, data: Vec<u8>) -> Result<usize> {
            Ok(data.len())
        }

        /// Reads the window and the context.
        async fn who(
            self: Arc<Self>,
            window: CallerWindow,
            ctx: ExecutionContext,
        ) -> Result<String> {
            Ok(format!("{} {}", window.label(), ctx.get_handler().name()))
        }

        /// Never runs.
        async fn deny(self: Arc<Self>) -> Result<()> {
            Ok(())
        }
    }

    /// The class without a prefix.
    pub struct Plain;

    impl Injectable for Plain {
        type Dependencies = ();

        /// Creates the class. Never fails.
        async fn inject((): ()) -> Result<Self> {
            Ok(Self)
        }
    }

    impl Controller for Plain {
        type Injectables = ();

        /// Declares the command.
        fn routes((): ()) -> ControllerBuilder<Self> {
            ControllerBuilder::new("").route(command("ping").handler(Self::ping))
        }
    }

    impl Plain {
        /// Returns nothing.
        async fn ping(self: Arc<Self>) -> Result<()> {
            Ok(())
        }
    }
}

/// Calls every command of `M` with right and wrong payloads. Returns each call with its answer, and the events.
async fn answers<M: Module>() -> Vec<(String, std::result::Result<Value, Value>)> {
    let module = Test::create_testing_module::<M>()
        .override_provider::<WindowEmitter>()
        .use_value(Arc::new(WindowEmitter::recording()))
        .compile()
        .await
        .unwrap();
    let emitter = module.get::<WindowEmitter>().unwrap();
    let app = RunningApp::start(module.create_application())
        .await
        .unwrap();
    let client = app.client();
    let calls = [
        ("ping", json!({})),
        ("cats.ping", json!({})),
        ("find", json!({ "id": 1 })),
        ("cats.find", json!({ "id": 1 })),
        ("cats.find", json!({ "id": 9 })),
        ("cats.find", json!({ "id": "x" })),
        ("cats.find", json!({})),
        ("cats.maybe", json!({ "id": 3 })),
        ("cats.maybe", json!({})),
        ("cats.create", json!({ "name": "Tom" })),
        ("cats.create", json!({ "name": "" })),
        ("cats.create", json!({})),
        ("cats.nested", json!({ "cat": { "name": "Tom" } })),
        ("cats.nested", json!({ "cat": { "name": "" } })),
        ("cats.owner.set", json!({ "ownerId": 5, "catId": "7" })),
        ("cats.owner.set", json!({ "ownerId": 5, "catId": "x" })),
        ("cats.owner.set", json!({ "owner": 5, "catId": "7" })),
        ("cats.number", json!("12")),
        ("cats.number", json!("x")),
        ("cats.photo", json!({})),
        ("cats.who", json!({})),
        ("cats.deny", json!({})),
    ];
    let mut answers = Vec::new();
    for (name, payload) in calls {
        let call = format!("{name} {payload}");
        answers.push((call, client.invoke(name, payload).await));
    }
    for name in ["cats.photo", "cats.find"] {
        let answer = client.invoke_bytes(name, vec![1, 2, 3]).await;
        answers.push((format!("{name} bytes"), answer));
    }
    for event in emitter.events() {
        answers.push((event.event, Ok(event.payload)));
    }
    app.stop().await.unwrap();
    answers
}

/// AP-R2, AP-R5 to AP-R8, and scenario 8 of the spec: both forms answer alike, and as the rules say.
#[tokio::test]
async fn both_forms_give_the_same_answers() {
    let sugar = answers::<sugar::App>().await;
    let by_hand = answers::<by_hand::App>().await;
    assert_eq!(sugar, by_hand);

    let of = |call: &str| {
        let found = sugar.iter().find(|(name, _)| name == call);
        found.unwrap_or_else(|| panic!("{call}")).1.clone()
    };
    let status = |call: &str| of(call).unwrap_err()["statusCode"].as_u64().unwrap();
    // Names with and without a prefix.
    assert_eq!(of("ping {}"), Ok(Value::Null));
    assert_eq!(status("cats.ping {}"), 404);
    assert_eq!(status(r#"find {"id":1}"#), 404);
    // A field of the same name.
    assert_eq!(of(r#"cats.find {"id":1}"#), Ok(json!("Tom")));
    assert_eq!(status(r#"cats.find {"id":9}"#), 404);
    let missing = of("cats.find {}").unwrap_err();
    assert_eq!(missing["statusCode"], 400);
    assert!(missing["message"].to_string().contains("id"), "{missing}");
    assert_eq!(of("cats.maybe {}"), Ok(Value::Null));
    // The whole payload, and `Validate`.
    assert_eq!(of(r#"cats.create {"name":"Tom"}"#), Ok(json!("Tom")));
    assert_eq!(status(r#"cats.create {"name":""}"#), 400);
    assert_eq!(status(r#"cats.nested {"cat":{"name":""}}"#), 400);
    // Other names and pipes.
    assert_eq!(
        of(r#"cats.owner.set {"catId":"7","ownerId":5}"#),
        Ok(json!([5, 7]))
    );
    assert_eq!(status(r#"cats.owner.set {"catId":"7","owner":5}"#), 400);
    assert_eq!(of(r#"cats.number "12""#), Ok(json!(12)));
    // The window, the context, bytes and a guard.
    assert_eq!(of("cats.who {}"), Ok(json!("test who")));
    assert_eq!(of("cats.photo bytes"), Ok(json!(3)));
    assert_eq!(status("cats.photo {}"), 400);
    assert_eq!(status("cats.find bytes"), 400);
    assert_eq!(status("cats.deny {}"), 403);
    // One event: the calls that failed sent none.
    assert_eq!(of("cats:created"), Ok(json!("Tom")));
    assert_eq!(sugar.len(), 25);
}

/// AP-R9: a class that is a controller declares commands with the macros of the core.
mod mixed {
    use super::*;
    use pravel_app::{command, command_field};

    /// Answers over HTTP and in a window.
    #[controller("cats")]
    impl Cats {
        /// Answers `GET /cats/:id`.
        #[get(":id")]
        async fn over_http(id: u64) -> Result<String> {
            super::find(id)
        }

        /// Answers `invoke("cats.find", { id })`.
        #[route(command("cats.find"))]
        async fn in_window(#[custom(command_field("id").to::<u64>())] id: u64) -> Result<String> {
            super::find(id)
        }
    }

    /// The root module.
    #[module(controllers = [Cats])]
    pub struct App;
}

/// AP-R9: the form for a class with routes and commands works.
#[tokio::test]
async fn a_controller_can_have_commands_too() {
    let app = Factory::create::<mixed::App>().await.unwrap();
    let app = RunningApp::start(app).await.unwrap();
    let answer = app.client().invoke("cats.find", json!({ "id": 1 })).await;
    assert_eq!(answer, Ok(json!("Tom")));
    app.stop().await.unwrap();
}
