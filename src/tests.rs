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
    upload_dir: String,
}

struct Page {
    status: StatusCode,
    location: String,
    cookie: Option<String>,
    body: String,
}

impl App {
    async fn new() -> Self {
        Self::with_google(None).await
    }

    async fn with_google(google: Option<crate::google::GoogleConfig>) -> Self {
        // 接続ごとに別のメモリDBにならないよう、1接続に固定する。
        let db = SqlitePoolOptions::new()
            .max_connections(1)
            .idle_timeout(None)
            .max_lifetime(None)
            .connect_with(SqliteConnectOptions::new().in_memory(true))
            .await
            .unwrap();
        sqlx::migrate!("./migrations").run(&db).await.unwrap();
        let upload_dir = std::env::temp_dir()
            .join("shisha-cellar-tests")
            .to_string_lossy()
            .into_owned();
        let router = crate::build_app(db.clone(), upload_dir.clone(), false, google).await;
        Self {
            router,
            db,
            upload_dir,
        }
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
            "登録済みのブランド: 1件 / 未登録の有名ブランド: 31件",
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
    let form = app.get(&owner, "/flavors/new").await.body;
    for grams in [50, 100, 200] {
        assert!(form.contains(&format!("data-capacity-preset=\"{grams}\"")));
    }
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

/// 認可コードをそのままユーザーIDとして返す、Googleの代わりのサーバー。
async fn fake_google() -> crate::google::GoogleConfig {
    use axum::routing::{get, post};
    use axum::{http::HeaderMap, Form, Json};
    use std::collections::HashMap;
    let router = Router::new()
        .route(
            "/token",
            post(|Form(form): Form<HashMap<String, String>>| async move {
                assert_eq!(form["client_secret"], "secret");
                assert_eq!(
                    form["redirect_uri"],
                    "https://app.test/auth/google/callback"
                );
                assert_eq!(form["code_verifier"].len(), 64);
                Json(HashMap::from([("access_token", form["code"].clone())]))
            }),
        )
        .route(
            "/userinfo",
            get(|headers: HeaderMap| async move {
                let token = headers["authorization"].to_str().unwrap().to_string();
                let sub = token.trim_start_matches("Bearer ").to_string();
                Json(HashMap::from([("sub", sub), ("name", "Taro".to_string())]))
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    crate::google::GoogleConfig {
        client_id: "id".to_string(),
        client_secret: "secret".to_string(),
        public_url: "https://app.test".to_string(),
        token_url: format!("{base}/token"),
        userinfo_url: format!("{base}/userinfo"),
    }
}

/// Googleの画面から戻ってくるURLを作る。`start`は/auth/googleか連携ボタンの応答。
fn google_callback(start: &Page, sub: &str) -> String {
    assert!(start
        .location
        .starts_with("https://accounts.google.com/o/oauth2/v2/auth?"));
    let state = start.location.split("&state=").nth(1).unwrap();
    let state = state.split('&').next().unwrap();
    format!("/auth/google/callback?code={sub}&state={state}")
}

#[tokio::test]
async fn google_login_is_hidden_until_configured() {
    let app = App::new().await;
    assert!(!app.get("", "/login").await.body.contains("/auth/google"));
    assert_eq!(app.get("", "/auth/google").await.location, "/login");
    let callback = app.get("", "/auth/google/callback?code=a&state=b").await;
    assert_eq!(callback.location, "/login");
    let owner = app.register("owner").await;
    let page = app.get(&owner, "/profile/edit").await.body;
    assert!(!page.contains("/profile/google"));
}

#[tokio::test]
async fn new_google_user_registers_once_and_logs_in_again() {
    let app = App::with_google(Some(fake_google().await)).await;
    assert!(app.get("", "/login").await.body.contains("/auth/google"));

    let start = app.get("", "/auth/google").await;
    let cookie = start.cookie.clone().unwrap();
    // stateが違うものと、別のブラウザで開いたものは受け付けない。
    let url = google_callback(&start, "g1");
    assert_eq!(app.get("", &url).await.status, StatusCode::OK);
    let start = app.get(&cookie, "/auth/google").await;
    let forged = "/auth/google/callback?code=g1&state=forged";
    assert_eq!(app.get(&cookie, forged).await.status, StatusCode::OK);
    // 失敗した時点で使い切りになる。
    let url = google_callback(&start, "g1");
    assert_eq!(app.get(&cookie, &url).await.status, StatusCode::OK);

    let start = app.get(&cookie, "/auth/google").await;
    let page = app.get(&cookie, &google_callback(&start, "g1")).await;
    assert_eq!(page.location, "/auth/google/register");
    let form = app.get(&cookie, &page.location).await.body;
    assert!(form.contains("value=\"Taro\""));
    let page = app
        .post(&cookie, "/auth/google/register", "display_name=Taro")
        .await;
    assert_eq!(page.location, "/");
    let user = page.cookie.unwrap();
    assert_ne!(user, cookie, "セッションIDは作り直す");
    assert_eq!(app.get(&user, "/").await.status, StatusCode::OK);

    // パスワードがないので解除できず、空のパスワードでも入れない。
    app.post(&user, "/profile/google/unlink", "").await;
    let (username, sub): (String, Option<String>) =
        sqlx::query_as("SELECT username, google_sub FROM users")
            .fetch_one(&app.db)
            .await
            .unwrap();
    assert_eq!(sub.as_deref(), Some("g1"));
    let form = format!("username={username}&password=");
    assert_eq!(app.post("", "/login", &form).await.status, StatusCode::OK);

    let start = app.get("", "/auth/google").await;
    let cookie = start.cookie.clone().unwrap();
    let page = app.get(&cookie, &google_callback(&start, "g1")).await;
    assert_eq!(page.location, "/");
    let (count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM users")
        .fetch_one(&app.db)
        .await
        .unwrap();
    assert_eq!(count, 1);
}

#[tokio::test]
async fn existing_user_can_link_and_unlink_google() {
    let app = App::with_google(Some(fake_google().await)).await;
    let owner = app.register("owner").await;
    let other = app.register("other").await;

    let start = app.post(&owner, "/profile/google/link", "").await;
    let page = app.get(&owner, &google_callback(&start, "g1")).await;
    assert_eq!(page.location, "/profile/edit");
    let page = app.get(&owner, "/profile/edit").await.body;
    assert!(page.contains("連携を解除する"));

    // 同じGoogleアカウントを別のユーザーには連携できない。
    let start = app.post(&other, "/profile/google/link", "").await;
    let page = app.get(&other, &google_callback(&start, "g1")).await;
    assert_eq!(page.location, "/profile/edit?google=in_use");
    let page = app.get(&other, &page.location).await.body;
    assert!(page.contains("連携済みです") && page.contains("Googleと連携する"));

    let start = app.get("", "/auth/google").await;
    let cookie = start.cookie.clone().unwrap();
    let page = app.get(&cookie, &google_callback(&start, "g1")).await;
    assert_eq!(page.location, "/");
    let profile = app.get(&page.cookie.unwrap(), "/users/1").await;
    assert_eq!(profile.status, StatusCode::OK);

    app.post(&owner, "/profile/google/unlink", "").await;
    let page = app.get(&owner, "/profile/edit").await.body;
    assert!(page.contains("Googleと連携する"));
}

#[tokio::test]
async fn image_is_optional_and_the_name_is_shown_instead() {
    let app = App::new().await;
    let owner = app.register("owner").await;
    // 画像を選ばずに送信したときに、ブラウザが実際に送る形。
    let post = |uri: &'static str, fields: &'static str, file: &'static str| {
        let body = format!(
            "{fields}--X\r\nContent-Disposition: form-data; name=\"{file}\"; filename=\"\"\r\nContent-Type: application/octet-stream\r\n\r\n\r\n--X--\r\n"
        );
        let request = Request::post(uri)
            .header(header::COOKIE, &owner)
            .header(header::CONTENT_TYPE, "multipart/form-data; boundary=X")
            .body(Body::from(body))
            .unwrap();
        app.send(request)
    };
    let brand = "--X\r\nContent-Disposition: form-data; name=\"name\"\r\n\r\nNoLogo\r\n";
    let page = post("/brands", brand, "logo").await;
    assert_eq!(page.location, "/brands/1", "{}", page.body);
    let flavor = "--X\r\nContent-Disposition: form-data; name=\"name\"\r\n\r\nMint\r\n--X\r\nContent-Disposition: form-data; name=\"brand_id\"\r\n\r\n1\r\n--X\r\nContent-Disposition: form-data; name=\"flavor_kind\"\r\n\r\ndark\r\n";
    let page = post("/flavors", flavor, "box_image").await;
    assert_eq!(page.location, "/flavors/1", "{}", page.body);

    let mix = [("name", "Night"), ("flavor_ids", "1")];
    app.post_multipart(&owner, "/mixes", &mix).await;
    for (uri, expected) in [
        ("/brands/1", "detail-image--placeholder\">NoLogo<"),
        ("/flavors", "card-image--placeholder\">Mint<"),
        ("/flavors/1", "detail-image--placeholder\">Mint<"),
        ("/mixes", "mix-thumb--placeholder\">Mint<"),
    ] {
        let body = app.get(&owner, uri).await.body;
        assert!(body.contains(expected), "{uri}");
    }
}

#[tokio::test]
async fn logos_added_later_are_filled_unless_removed() {
    let app = App::new().await;
    let owner = app.register("owner").await;
    // 同梱ロゴを追加する前に登録したブランドを再現する。
    sqlx::query(
        "INSERT INTO brands (owner_user_id, ledger_id, name) VALUES (1, 1, 'azure'), (1, 1, 'Alfakhama'), (1, 1, 'Unknown')",
    )
    .execute(&app.db)
    .await
    .unwrap();
    crate::brand_templates::fill_missing_logos(&app.db, &app.upload_dir).await;
    let logos = || async {
        sqlx::query_as::<_, (Option<String>,)>("SELECT logo_image_path FROM brands ORDER BY id")
            .fetch_all(&app.db)
            .await
            .unwrap()
            .into_iter()
            .map(|(path,)| path.is_some())
            .collect::<Vec<_>>()
    };
    assert_eq!(logos().await, [true, true, false]);

    let removed = [("name", "azure"), ("remove_logo", "1")];
    app.post_multipart(&owner, "/brands/1/edit", &removed).await;
    crate::brand_templates::fill_missing_logos(&app.db, &app.upload_dir).await;
    assert_eq!(logos().await, [false, true, false]);
}

#[tokio::test]
async fn misspelled_brands_are_merged_or_renamed() {
    let app = App::new().await;
    app.register("a").await;
    app.register("b").await;
    // a: 正しいブランドもある。b: 誤った綴りだけ。
    let setup = "
        INSERT INTO brands (id, owner_user_id, ledger_id, name, reading) VALUES
            (1, 1, 1, 'Al fakhama', NULL), (2, 1, 1, 'Al Fakhamah', NULL), (3, 1, 1, 'MARAKI', 'マラキ'),
            (4, 2, 2, 'alfakhama', 'アルファカマ'), (5, 2, 2, 'Other', NULL);
        INSERT INTO flavors (id, owner_user_id, ledger_id, brand_id, name, flavor_kind) VALUES
            (1, 1, 1, 1, 'シナモン', 'blonde'), (2, 2, 2, 4, 'Mint', 'blonde');
        INSERT INTO mixes (id, owner_user_id, ledger_id, name) VALUES (1, 1, 1, 'Night');
        INSERT INTO mix_flavors (mix_id, flavor_id) VALUES (1, 1);";
    sqlx::raw_sql(setup).execute(&app.db).await.unwrap();
    sqlx::raw_sql(include_str!("../migrations/0013_fix_brand_spellings.sql"))
        .execute(&app.db)
        .await
        .unwrap();

    let brands: Vec<(i64, String, Option<String>)> =
        sqlx::query_as("SELECT id, name, reading FROM brands ORDER BY id")
            .fetch_all(&app.db)
            .await
            .unwrap();
    let row = |id, name: &str, reading: Option<&str>| (id, name.into(), reading.map(Into::into));
    assert_eq!(
        brands,
        [
            row(2, "Al Fakhamah", None),
            row(3, "MALAKI", Some("マラキ")),
            row(4, "Al Fakhamah", Some("アルファハマ")),
            row(5, "Other", None),
        ]
    );
    let flavors: Vec<(i64, i64)> = sqlx::query_as("SELECT id, brand_id FROM flavors ORDER BY id")
        .fetch_all(&app.db)
        .await
        .unwrap();
    assert_eq!(flavors, [(1, 2), (2, 4)]);
    let (kept,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM mix_flavors WHERE flavor_id = 1")
        .fetch_one(&app.db)
        .await
        .unwrap();
    assert_eq!(kept, 1);
}

#[tokio::test]
async fn brand_deletion_moves_flavors_and_checks_the_owner() {
    let app = App::new().await;
    let owner = app.register("owner").await;
    let other = app.register("other").await;
    let setup = "
        INSERT INTO brands (id, owner_user_id, ledger_id, name, primary_kind) VALUES
            (1, 1, 1, 'Old', 'non_nicotine'), (2, 1, 1, 'New', 'dark'), (3, 1, 1, 'Zed', 'blonde'),
            (4, 2, 2, 'Foreign', NULL);
        INSERT INTO flavors (id, owner_user_id, ledger_id, brand_id, name, flavor_kind) VALUES
            (1, 1, 1, 1, 'Mint', 'dark'), (2, 1, 1, 3, 'Mint', 'dark');";
    sqlx::raw_sql(setup).execute(&app.db).await.unwrap();

    // ブロンド → ダーク → ノンニコチンの順に並ぶ。
    let list = app.get(&owner, "/brands").await.body;
    let at = |name: &str| list.find(&format!("<div>{name}</div>")).unwrap();
    assert!(at("Zed") < at("New") && at("New") < at("Old"));

    let delete = |cookie: String, id: i64, move_to: &'static str| {
        let request = Request::post(format!("/brands/{id}/delete"))
            .header(header::COOKIE, cookie)
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .body(Body::from(format!("move_to={move_to}")))
            .unwrap();
        app.send(request)
    };
    // 拒否: 他人のブランド、移動先なし、他人の移動先、自分自身、同名のフレーバーがある移動先
    for (cookie, id, move_to) in [
        (&other, 3, ""),
        (&owner, 1, ""),
        (&owner, 1, "4"),
        (&owner, 1, "1"),
        (&owner, 1, "3"),
    ] {
        let page = delete(cookie.clone(), id, move_to).await;
        assert!(page.location.contains("delete_error"), "{id} {move_to}");
    }
    let edit = app
        .get(&owner, "/brands/1/edit?delete_error=same_name")
        .await;
    assert!(edit.body.contains("同じ名前のフレーバー"));
    assert!(edit.body.contains("<option value=\"2\">New</option>"));

    assert_eq!(delete(owner.clone(), 1, "2").await.location, "/brands/2");
    let rows: Vec<(i64, i64)> = sqlx::query_as("SELECT id, brand_id FROM flavors ORDER BY id")
        .fetch_all(&app.db)
        .await
        .unwrap();
    assert_eq!(rows, [(1, 2), (2, 3)]);
    let (left,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM brands")
        .fetch_one(&app.db)
        .await
        .unwrap();
    assert_eq!(left, 3);
}

#[tokio::test]
async fn every_famous_brand_gets_its_logo_by_name() {
    let app = App::new().await;
    app.register("owner").await;
    let mut names: Vec<&str> = crate::brand_templates::BRAND_TEMPLATES
        .iter()
        .map(|t| t.name)
        .collect();
    names.extend(["alwaha", "golden_layalina"]);
    for name in &names {
        sqlx::query("INSERT INTO brands (owner_user_id, ledger_id, name) VALUES (1, 1, ?)")
            .bind(name)
            .execute(&app.db)
            .await
            .unwrap();
    }
    crate::brand_templates::fill_missing_logos(&app.db, &app.upload_dir).await;
    let missing: Vec<(String,)> =
        sqlx::query_as("SELECT name FROM brands WHERE logo_image_path IS NULL")
            .fetch_all(&app.db)
            .await
            .unwrap();
    assert_eq!(missing, []);
}

#[tokio::test]
async fn only_untouched_descriptions_are_refreshed() {
    let app = App::new().await;
    app.register("owner").await;
    let old = include_str!("old_brand_descriptions.tsv")
        .lines()
        .filter_map(|l| l.split_once('\t'))
        .filter(|(slug, _)| *slug == "darkside")
        .map(|(_, text)| text.to_string());
    // 名前を変えていても、説明が以前のままなら更新する。
    let texts: Vec<String> = old.chain(["自分で書いた説明".to_string()]).collect();
    assert!(texts.len() > 2);
    for (i, text) in texts.iter().enumerate() {
        sqlx::query(
            "INSERT INTO brands (owner_user_id, ledger_id, name, description) VALUES (1, 1, ?, ?)",
        )
        .bind(format!("Brand {i}"))
        .bind(text)
        .execute(&app.db)
        .await
        .unwrap();
    }
    crate::brand_templates::refresh_descriptions(&app.db).await;
    let after: Vec<(String,)> = sqlx::query_as("SELECT description FROM brands ORDER BY id")
        .fetch_all(&app.db)
        .await
        .unwrap();
    let latest = crate::brand_templates::find("darkside")
        .unwrap()
        .description;
    let (own, refreshed) = after.split_last().unwrap();
    assert_eq!(own.0, "自分で書いた説明");
    assert!(refreshed.iter().all(|(text,)| text == latest));
}
