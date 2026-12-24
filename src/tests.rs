//! ルーターを丸ごと動かす統合テスト。閲覧権限・ミックス・在庫など、壊れると困る動作を確認する。
use axum::body::{to_bytes, Body};
use axum::http::{header, Request, StatusCode};
use axum::Router;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use sqlx::SqlitePool;
use tower::ServiceExt;

struct App {
    router: Router,
    db: SqlitePool,
}

struct Page {
    status: StatusCode,
    location: String,
    cookie: Option<String>,
    body: String,
}

impl App {
    async fn new() -> Self {
        // 接続ごとに別のメモリDBにならないよう、1接続に固定する。
        let db = SqlitePoolOptions::new()
            .max_connections(1)
            .idle_timeout(None)
            .max_lifetime(None)
            .connect_with(SqliteConnectOptions::new().in_memory(true))
            .await
            .unwrap();
        sqlx::migrate!("./migrations").run(&db).await.unwrap();
        let uploads = std::env::temp_dir().join("shisha-cellar-tests");
        let router =
            crate::build_app(db.clone(), uploads.to_string_lossy().into_owned(), false).await;
        Self { router, db }
    }

    async fn send(&self, request: Request<Body>) -> Page {
        let response = self.router.clone().oneshot(request).await.unwrap();
        let text = |name| {
            response
                .headers()
                .get(name)
                .map(|v: &header::HeaderValue| v.to_str().unwrap().to_string())
        };
        let (location, cookie) = (text(header::LOCATION), text(header::SET_COOKIE));
        let status = response.status();
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        Page {
            status,
            location: location.unwrap_or_default(),
            cookie: cookie.map(|c| c.split(';').next().unwrap().to_string()),
            body: String::from_utf8_lossy(&body).into_owned(),
        }
    }

    async fn get(&self, cookie: &str, uri: &str) -> Page {
        let request = Request::get(uri).header(header::COOKIE, cookie);
        self.send(request.body(Body::empty()).unwrap()).await
    }

    async fn post(&self, cookie: &str, uri: &str, form: &str) -> Page {
        let request = Request::post(uri)
            .header(header::COOKIE, cookie)
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded");
        self.send(request.body(Body::from(form.to_string())).unwrap())
            .await
    }

    async fn post_multipart(&self, cookie: &str, uri: &str, fields: &[(&str, &str)]) -> Page {
        let mut body = String::new();
        for (name, value) in fields {
            body += &format!(
                "--X\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n"
            );
        }
        body += "--X--\r\n";
        let request = Request::post(uri)
            .header(header::COOKIE, cookie)
            .header(header::CONTENT_TYPE, "multipart/form-data; boundary=X");
        self.send(request.body(Body::from(body)).unwrap()).await
    }

    async fn register(&self, name: &str) -> String {
        let form = format!(
            "username={name}&display_name={name}&password=password1&password_confirm=password1"
        );
        self.post("", "/register", &form).await.cookie.unwrap()
    }

    /// ユーザー1がフレーバー2種(各100g、満タン)と、10g/20gのミックスを持つ状態を作る。
    async fn seed_mix(&self, cookie: &str) {
        for name in ["Mint", "Grape"] {
            let fields = [
                ("name", name),
                ("new_brand_name", "B"),
                ("flavor_kind", "dark"),
            ];
            let page = self.post_multipart(cookie, "/flavors", &fields).await;
            assert!(page.location.starts_with("/flavors/"), "{}", page.body);
        }
        sqlx::query("UPDATE flavors SET capacity_grams = 100")
            .execute(&self.db)
            .await
            .unwrap();
        let page = self.post_multipart(cookie, "/mixes", &MIX).await;
        assert_eq!(page.location, "/mixes/1", "{}", page.body);
    }

    async fn stock(&self) -> Vec<f64> {
        sqlx::query_as::<_, (f64,)>("SELECT remaining_percent FROM flavors ORDER BY id")
            .fetch_all(&self.db)
            .await
            .unwrap()
            .into_iter()
            .map(|(p,)| p)
            .collect()
    }

    async fn share_token(&self) -> String {
        sqlx::query_as::<_, (String,)>("SELECT share_token FROM users WHERE id = 1")
            .fetch_one(&self.db)
            .await
            .unwrap()
            .0
    }
}

const MIX: [(&str, &str); 7] = [
    ("name", "Night"),
    ("flavor_ids", "1"),
    ("flavor_ids", "2"),
    ("ratio_1", "40"),
    ("ratio_2", "60"),
    ("grams_1", "10"),
    ("grams_2", "20"),
];

#[tokio::test]
async fn other_users_data_requires_a_live_share_url() {
    let app = App::new().await;
    let owner = app.register("owner").await;
    let guest = app.register("guest").await;
    app.seed_mix(&owner).await;

    let private = [
        "/users/1",
        "/brands?user_id=1",
        "/flavors?user_id=1",
        "/mixes?user_id=1",
        "/inventory?user_id=1",
        "/brands/1",
        "/flavors/1",
        "/mixes/1",
    ];
    for uri in private {
        assert_eq!(
            app.get(&guest, uri).await.status,
            StatusCode::SEE_OTHER,
            "{uri}"
        );
        assert_eq!(app.get(&owner, uri).await.status, StatusCode::OK, "{uri}");
    }
    app.post(&guest, "/flavors/1/rating", "rating=1").await;
    app.post(&guest, "/mixes/1/comments", "body=hi").await;
    let written: (i64,) = sqlx::query_as(
        "SELECT (SELECT COUNT(*) FROM flavor_ratings) + (SELECT COUNT(*) FROM mix_comments)",
    )
    .fetch_one(&app.db)
    .await
    .unwrap();
    assert_eq!(written.0, 0);

    app.post(&owner, "/profile/share", "").await;
    let url = format!("/u/{}", app.share_token().await);
    let anonymous = app.get("", &url).await;
    assert_eq!(anonymous.status, StatusCode::OK);
    assert!(anonymous.body.contains("Mint"));
    // 未ログインの人は共有ページだけで、詳細には進めない。
    assert_eq!(app.get("", "/flavors/1").await.location, "/login");

    // URLを開くまでは、発行済みでも見られない。
    assert_eq!(
        app.get(&guest, "/flavors/1").await.status,
        StatusCode::SEE_OTHER
    );
    app.get(&guest, &url).await;
    for uri in private {
        assert_eq!(app.get(&guest, uri).await.status, StatusCode::OK, "{uri}");
    }
    // 閲覧できても書き換えはできない。
    app.post(&guest, "/mixes/1/delete", "").await;
    app.post(&guest, "/mixes/1/consume", "").await;
    assert_eq!(app.stock().await, [100.0, 100.0]);
    assert_eq!(app.get(&owner, "/mixes/1").await.status, StatusCode::OK);

    app.post(&owner, "/profile/share", "").await;
    assert_eq!(app.get("", &url).await.status, StatusCode::NOT_FOUND);
    assert_eq!(
        app.get(&guest, "/flavors/1").await.status,
        StatusCode::SEE_OTHER
    );

    let url = format!("/u/{}", app.share_token().await);
    app.get(&guest, &url).await;
    app.post(&owner, "/profile/share/stop", "").await;
    assert_eq!(app.get("", &url).await.status, StatusCode::NOT_FOUND);
    assert_eq!(
        app.get(&guest, "/flavors/1").await.status,
        StatusCode::SEE_OTHER
    );
}

#[tokio::test]
async fn private_mix_is_hidden_from_share_url_visitors() {
    let app = App::new().await;
    let owner = app.register("owner").await;
    let guest = app.register("guest").await;
    app.seed_mix(&owner).await;
    app.post(&owner, "/profile/share", "").await;
    let url = format!("/u/{}", app.share_token().await);
    assert!(app.get(&guest, &url).await.body.contains("Night"));

    app.post(&owner, "/mixes/1/visibility", "is_public=").await;
    assert!(!app.get("", &url).await.body.contains("Night"));
    assert_eq!(
        app.get(&guest, "/mixes/1").await.status,
        StatusCode::SEE_OTHER
    );
    assert!(!app.get(&guest, "/flavors/1").await.body.contains("Night"));

    app.post(&owner, "/mixes/1/visibility", "is_public=1").await;
    assert_eq!(app.get(&guest, "/mixes/1").await.status, StatusCode::OK);
}

#[tokio::test]
async fn user_list_and_admin_are_admin_only() {
    let app = App::new().await;
    let admin = app.register("admin").await; // 最初のユーザーが管理者になる
    let member = app.register("member").await;
    app.post(&member, "/requests", "body=dark+mode+please")
        .await;

    for uri in ["/users", "/admin"] {
        assert_eq!(app.get(&admin, uri).await.status, StatusCode::OK);
        assert_eq!(app.get(&member, uri).await.location, "/");
    }
    assert!(app
        .get(&admin, "/admin")
        .await
        .body
        .contains("dark mode please"));

    app.post(&member, "/admin/changelog", "title=evil").await;
    app.post(&admin, "/admin/changelog", "title=release").await;
    let home = app.get(&member, "/").await.body;
    assert!(home.contains("release") && !home.contains("evil"));
}

#[tokio::test]
async fn making_a_mix_can_be_repeated_and_undone() {
    let app = App::new().await;
    let owner = app.register("owner").await;
    app.seed_mix(&owner).await;

    app.post(&owner, "/mixes/1/consume", "made_on=2026-12-01")
        .await;
    app.post(&owner, "/mixes/1/consume", "made_on=2026-12-02")
        .await;
    assert_eq!(app.stock().await, [80.0, 60.0]);
    let page = app.get(&owner, "/mixes/1").await.body;
    assert!(page.contains("2026-12-01") && page.contains("2026-12-02"));

    app.post(&owner, "/mixes/1/makes/1/undo", "").await;
    app.post(&owner, "/mixes/1/makes/1/undo", "").await; // 二重に押しても戻しすぎない
    assert_eq!(app.stock().await, [90.0, 80.0]);

    // 在庫が足りない場合は0で止まり、取り消すと実際に減った分だけ戻る。
    sqlx::query("UPDATE flavors SET remaining_percent = 5")
        .execute(&app.db)
        .await
        .unwrap();
    app.post(&owner, "/mixes/1/consume", "").await;
    assert_eq!(app.stock().await, [0.0, 0.0]);
    app.post(&owner, "/mixes/1/makes/3/undo", "").await;
    assert_eq!(app.stock().await, [5.0, 5.0]);
}

#[tokio::test]
async fn mixes_can_be_edited_and_deleted() {
    let app = App::new().await;
    let owner = app.register("owner").await;
    app.seed_mix(&owner).await;

    let edited = [
        ("name", "Day"),
        ("flavor_ids", "2"),
        ("ratio_2", "100"),
        ("is_private", "1"),
    ];
    let page = app.post_multipart(&owner, "/mixes/1/edit", &edited).await;
    assert_eq!(page.location, "/mixes/1", "{}", page.body);
    let page = app.get(&owner, "/mixes/1").await.body;
    assert!(page.contains("Day") && page.contains("Grape") && !page.contains("Mint"));
    assert!(page.contains("非公開（自分だけに表示されます）"));

    // 不正な入力ではフォームが入力値つきで戻り、保存済みの内容は変わらない。
    for bad in ["0", "101", "NaN", "abc"] {
        let fields = [("name", "Bad"), ("flavor_ids", "2"), ("ratio_2", bad)];
        let page = app.post_multipart(&owner, "/mixes/1/edit", &fields).await;
        assert_eq!(page.status, StatusCode::OK, "{bad}");
        assert!(page.body.contains("value=\"Bad\""), "{bad}");
    }
    let foreign = [("name", "Bad"), ("flavor_ids", "999")];
    app.post_multipart(&owner, "/mixes/1/edit", &foreign).await;
    let page = app.get(&owner, "/mixes/1").await.body;
    assert!(page.contains("Day") && page.contains("Grape"));

    app.post(&owner, "/mixes/1/delete", "").await;
    assert_eq!(app.get(&owner, "/mixes/1").await.location, "/mixes");
}

#[tokio::test]
async fn famous_brand_is_registered_once_from_template() {
    let app = App::new().await;
    let owner = app.register("owner").await;
    assert!(app
        .get(&owner, "/brands")
        .await
        .body
        .contains("value=\"al-fakher\""));

    for _ in 0..2 {
        let page = app
            .post(&owner, "/brands/from-template", "slug=al-fakher")
            .await;
        assert_eq!(page.location, "/brands/1");
    }
    assert!(app
        .get(&owner, "/brands/1")
        .await
        .body
        .contains("アルファーヘル"));
    assert!(!app
        .get(&owner, "/brands")
        .await
        .body
        .contains("value=\"al-fakher\""));
    // 同梱ロゴがアップロード領域へコピーされ、実際に配信される。
    let (logo,): (String,) = sqlx::query_as("SELECT logo_image_path FROM brands WHERE id = 1")
        .fetch_one(&app.db)
        .await
        .unwrap();
    let image = app.get(&owner, &format!("/uploads/{logo}")).await;
    assert_eq!(image.status, StatusCode::OK);
}

#[tokio::test]
async fn empty_filters_do_not_break_lists() {
    let app = App::new().await;
    let owner = app.register("owner").await;
    app.seed_mix(&owner).await;
    for uri in [
        "/inventory?q=&kind=dark&brand_id=",
        "/flavors?q=&kind=&taste_category_id=&brand_id=",
        "/mixes?q=&brand_id=&kind=",
    ] {
        assert_eq!(app.get(&owner, uri).await.status, StatusCode::OK, "{uri}");
    }
}

#[tokio::test]
async fn lists_show_the_number_of_matches() {
    let app = App::new().await;
    let owner = app.register("owner").await;
    app.seed_mix(&owner).await;
    for (uri, expected) in [
        ("/flavors", "該当するフレーバー: 2件"),
        ("/flavors?q=Mint", "該当するフレーバー: 1件"),
        ("/flavors?q=zzz", "該当するフレーバー: 0件"),
        ("/inventory?q=Grape", "該当するフレーバー: 1件"),
        ("/mixes?q=Night", "該当するミックス: 1件"),
        ("/mixes?q=zzz", "該当するミックス: 0件"),
        (
            "/brands",
            "登録済みのブランド: 1件 / 未登録の有名ブランド: 27件",
        ),
        (
            "/brands?q=Fakher",
            "登録済みのブランド: 0件 / 未登録の有名ブランド: 1件",
        ),
    ] {
        let page = app.get(&owner, uri).await.body;
        assert!(page.contains(expected), "{uri}");
    }
}

#[tokio::test]
async fn repeated_login_failures_are_blocked() {
    let app = App::new().await;
    app.register("owner").await;
    let login = |password: &'static str| {
        let app = &app;
        async move {
            let form = format!("username=owner&password={password}");
            app.post("", "/login", &form).await
        }
    };
    // 成功すると失敗回数は消える。
    for _ in 0..4 {
        assert_eq!(login("wrong").await.status, StatusCode::OK);
    }
    assert_eq!(login("password1").await.location, "/");
    for _ in 0..5 {
        assert_eq!(login("wrong").await.status, StatusCode::OK);
    }
    // 停止中は正しいパスワードでも入れない。
    let blocked = login("password1").await;
    assert_eq!(blocked.status, StatusCode::TOO_MANY_REQUESTS);
    assert!(blocked.body.contains("一時的に停止しています"));
}

#[tokio::test]
async fn flavor_capacity_can_be_set_on_registration() {
    let app = App::new().await;
    let owner = app.register("owner").await;
    let create = |name: &'static str, grams: &'static str| {
        let (app, owner) = (&app, &owner);
        async move {
            let fields = [
                ("name", name),
                ("new_brand_name", "B"),
                ("flavor_kind", "dark"),
                ("capacity_grams", grams),
            ];
            app.post_multipart(owner, "/flavors", &fields).await
        }
    };
    assert_eq!(create("Mint", "250").await.location, "/flavors/1");
    let page = app.get(&owner, "/flavors/1").await.body;
    assert!(page.contains("250g / 250g"));
    assert_eq!(create("Grape", "").await.location, "/flavors/2");
    // 不正な値では登録せず、入力した内容を残したままエラーを出す。
    for bad in ["0", "-5", "NaN", "abc"] {
        let page = create("Lemon", bad).await;
        assert_eq!(page.status, StatusCode::OK, "{bad}");
        assert!(page.body.contains("内容量は0より大きい数字"), "{bad}");
        assert!(page.body.contains("value=\"Lemon\""), "{bad}");
    }
}
